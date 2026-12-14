use crate::{Result, identifier, number};
use std::collections::BTreeMap;

use crate::units::{Dimension, Unit, validate_value};
#[derive(Debug, Clone)]
pub struct Provenance {
    pub record: String,
    pub review: String,
    pub conditions: String,
    pub audit: Option<(String, String)>,
}
impl Provenance {
    /// Existence of supporting text is neither identity verification nor test success.
    pub fn review_evidence(&self) -> &'static str {
        match (&*self.review, &self.audit) {
            ("reviewed" | "rejected", Some(_)) => "provided",
            ("reviewed" | "rejected", None) => "missing",
            _ => "not_reviewed",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub provenance: Option<Provenance>,
    pub value: f64,
    pub unit: Dimension,
    pub symbol: String,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct Catalog(pub(crate) BTreeMap<String, Part>);
impl Catalog {
    pub fn parse(text: &str) -> Result<Self> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if lines.next() != Some("id\tvalue\tunit\tsource") {
            return Err("catalog: expected tab separated id, value, unit, source".into());
        }
        let mut parts = BTreeMap::new();
        for (i, line) in lines.enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let row = i + 2;
            let fields: Vec<_> = line.split('\t').collect();
            let [id, raw, symbol, source] = fields.as_slice() else {
                return Err(format!("catalog row {row}: need four columns"));
            };
            if !identifier(id) || source.trim().is_empty() {
                return Err(format!("catalog row {row}: invalid ID or source"));
            }
            let value = number(raw).map_err(|e| format!("catalog row {row}: {e}"))?;
            let unit = Unit::coherent(symbol).map_err(|e| format!("catalog row {row}: {e}"))?;
            validate_value(symbol, value).map_err(|e| format!("catalog row {row}: {id} {e}"))?;
            let part = Part {
                provenance: None,
                value,
                unit,
                symbol: symbol.to_string(),
                source: source.to_string(),
            };
            if parts.insert(id.to_string(), part).is_some() {
                return Err(format!("duplicate catalog ID {id}"));
            }
        }
        if parts.is_empty() {
            return Err("empty catalog".into());
        }
        Ok(Self(parts))
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
}
