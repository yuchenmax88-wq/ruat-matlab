//! Versioned component records. A device revision is always selected and reviewed as a unit.
use crate::{
    Result,
    catalog::{Part, Provenance},
    identifier, number,
    report::quote,
    units::{Dimension, Unit, validate_value},
};
use std::collections::BTreeMap;
use std::fmt::Write;

pub const DATABASE_LIMIT: usize = 4 * 1024 * 1024;
const HEADER: &str = "id\trevision\tvalue\tunit\treview\tsource\tconditions";
const AUDIT: &str = "\treviewer\tevidence";
const DECISIONS: &str = "record\tdecision\treviewer\tevidence";

struct Parameter {
    value: f64,
    symbol: String,
    unit: Dimension,
    kind: crate::units::Kind,
}

pub(crate) struct Record {
    id: String,
    revision: u32,
    raw: String,
    symbol: String,
    parameters: BTreeMap<String, Parameter>,
    source: String,
    meta: Provenance,
}

fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains(char::is_control)
}

fn parameter(raw: &str, symbol: &str) -> Result<Parameter> {
    let value = number(raw)?;
    let parsed = Unit::parse(symbol)?;
    validate_value(symbol, value)?;
    Ok(Parameter {
        value,
        symbol: symbol.into(),
        unit: parsed.dimension,
        kind: parsed.legacy_parameter_kind(),
    })
}

impl Record {
    fn parse(row: &str, audited: bool) -> Result<Self> {
        if row.len() > 1024 {
            return Err("row exceeds 1024 bytes".into());
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [id, rev, raw, symbol, review, source, conditions, tail @ ..] = fields.as_slice()
        else {
            return Err("missing columns".into());
        };
        let revision = rev.parse::<u32>().map_err(|_| "invalid revision")?;
        if !identifier(id) || revision == 0 || revision.to_string() != *rev {
            return Err("invalid ID or revision".into());
        }
        if !matches!(*review, "demo" | "pending" | "reviewed" | "rejected") {
            return Err("invalid review status".into());
        }
        if !valid_text(source) || !valid_text(conditions) {
            return Err("invalid source or conditions".into());
        }
        let audit = match (audited, tail) {
            (false, []) | (true, ["", ""]) if *review != "rejected" => None,
            (true, [who, why])
                if matches!(*review, "reviewed" | "rejected")
                    && valid_text(who)
                    && valid_text(why) =>
            {
                Some((who.to_string(), why.to_string()))
            }
            _ => return Err("invalid reviewer, evidence or column count".into()),
        };
        let mut parameters = BTreeMap::new();
        if *symbol == "device" {
            for field in raw.split(';') {
                let (name, rest) = field.split_once('=').ok_or("expected field=value:unit")?;
                let (value, unit) = rest.split_once(':').ok_or("expected field unit")?;
                if !identifier(name) || parameters.len() >= 32 {
                    return Err("invalid field name or more than 32 fields".into());
                }
                if parameters
                    .insert(name.into(), parameter(value, unit)?)
                    .is_some()
                {
                    return Err(format!("duplicate field {name}"));
                }
            }
        } else {
            parameters.insert(String::new(), parameter(raw, symbol)?);
        }
        Ok(Self {
            id: id.to_string(),
            revision,
            raw: raw.to_string(),
            symbol: symbol.to_string(),
            parameters,
            source: source.to_string(),
            meta: Provenance {
                record: format!("{id}@{rev}"),
                review: review.to_string(),
                conditions: conditions.to_string(),
                audit,
            },
        })
    }
    fn schema(&self) -> impl Iterator<Item = (&str, Dimension, crate::units::Kind)> {
        self.parameters
            .iter()
            .map(|(k, p)| (k.as_str(), p.unit, p.kind))
    }
    pub(crate) fn bind(&self, slot: &str, parts: &mut BTreeMap<String, Part>) -> Result<()> {
        if self.meta.review == "rejected" {
            return Err(format!("rejected record {}", self.meta.record));
        }
        for (name, p) in &self.parameters {
            let id = if name.is_empty() {
                slot.to_owned()
            } else {
                format!("{slot}.{name}")
            };
            parts.insert(
                id,
                Part {
                    unit: p.unit,
                    value: p.value,
                    symbol: p.symbol.clone(),
                    source: self.source.clone(),
                    provenance: Some(self.meta.clone()),
                },
            );
        }
        Ok(())
    }
    fn json(&self) -> String {
        let parameters = self
            .parameters
            .iter()
            .map(|(name, p)| {
                format!(
                    r#"{{"field":{},"value":{},"unit":{}}}"#,
                    quote(name),
                    p.value,
                    quote(&p.symbol)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"source":{},"parameters":[{parameters}],"review_evidence":{},"identity_verified":false{}}}"#,
            quote(&self.source),
            quote(self.meta.review_evidence()),
            self.meta.json_fields()
        )
    }
}

/// Local index keyed by exact ID@revision. Batch operations produce a separate
/// validated file image; the original database is never mutated.
pub struct Database(pub(crate) BTreeMap<String, Record>);
impl Database {
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > DATABASE_LIMIT {
            return Err("database too large".into());
        }
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let header = lines.next().ok_or("missing header")?;
        let audited = header.strip_prefix(HEADER) == Some(AUDIT);
        if !audited && header != HEADER {
            return Err(format!("expected {HEADER}"));
        }
        let mut index = BTreeMap::new();
        for (i, row) in lines.enumerate() {
            let record =
                Record::parse(row, audited).map_err(|e| format!("database row {}: {e}", i + 2))?;
            let key = record.meta.record.clone();
            if index.insert(key.clone(), record).is_some() {
                return Err(format!("duplicate {key}"));
            }
        }
        if index.is_empty() {
            return Err("empty database".into());
        }
        let mut schemas = BTreeMap::new();
        for record in index.values() {
            if let Some(prev) = schemas.insert(&record.id, record)
                && prev.schema().ne(record.schema())
            {
                return Err(format!("field or unit changed for {}", record.id));
            }
        }
        Ok(Self(index))
    }

    pub(crate) fn encode_rows<'a>(records: impl Iterator<Item = &'a Record> + Clone) -> String {
        let audited = records.clone().any(|r| r.meta.audit.is_some());
        let mut out = HEADER.to_owned();
        if audited {
            out.push_str(AUDIT)
        }
        out.push('\n');
        for r in records {
            let _ = write!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.id, r.revision, r.raw, r.symbol, r.meta.review, r.source, r.meta.conditions
            );
            if audited {
                if let Some((who, why)) = &r.meta.audit {
                    let _ = write!(out, "\t{who}\t{why}");
                } else {
                    out.push_str("\t\t")
                }
            }
            out.push('\n');
        }
        out
    }

    pub fn inspect(&self, key: Option<&str>) -> Result<String> {
        let rows = match key {
            Some(k) => self
                .0
                .get(k)
                .ok_or_else(|| format!("missing record {k}"))?
                .json(),
            None => self
                .0
                .values()
                .map(Record::json)
                .collect::<Vec<_>>()
                .join(","),
        };
        Ok(format!(
            r#"{{"schema":1,"status":"ok","records":[{rows}]}}"#
        ))
    }

    fn validated_output(self, changed: usize) -> Result<(String, usize)> {
        let out = Self::encode_rows(self.0.values());
        // Check the final combined schema and output limits before creating any file.
        Self::parse(&out)?;
        Ok((out, changed))
    }

    pub fn import(mut self, batch: &str) -> Result<(String, usize)> {
        let incoming = Self::parse(batch)?;
        let count = incoming.0.len();
        for (key, record) in incoming.0 {
            if record.meta.review != "pending" {
                return Err(format!("{key}: import requires pending"));
            }
            if self.0.insert(key.clone(), record).is_some() {
                return Err(format!("duplicate {key}"));
            }
        }
        self.validated_output(count)
    }

    pub fn review(mut self, decisions: &str) -> Result<(String, usize)> {
        if decisions.len() > DATABASE_LIMIT {
            return Err("review file too large".into());
        }
        let mut lines = decisions.trim_start_matches('\u{feff}').lines();
        if lines.next() != Some(DECISIONS) {
            return Err(format!("expected {DECISIONS}"));
        }
        let mut count = 0;
        for (i, row) in lines.enumerate() {
            if row.len() > 1024 {
                return Err(format!("review row {} too long", i + 2));
            }
            let fields: Vec<_> = row.split('\t').collect();
            let [key, decision, who, why] = fields.as_slice() else {
                return Err(format!("review row {} needs four columns", i + 2));
            };
            let record = self
                .0
                .get_mut(*key)
                .ok_or_else(|| format!("missing record {key}"))?;
            if record.meta.review != "pending" {
                return Err(format!("{key} is not pending"));
            }
            if !matches!(*decision, "reviewed" | "rejected") || !valid_text(who) || !valid_text(why)
            {
                return Err(format!("{key}: invalid decision, reviewer or evidence"));
            }
            record.meta.review = decision.to_string();
            record.meta.audit = Some((who.to_string(), why.to_string()));
            count += 1;
        }
        if count == 0 {
            return Err("empty review".into());
        }
        self.validated_output(count)
    }
}
