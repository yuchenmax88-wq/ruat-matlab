use super::*;

#[derive(Debug)]
pub struct Evidence {
    pub source: String,
    pub revision: String,
    pub conditions: String,
    tolerances: BTreeMap<String, (f64, f64)>,
}
impl Evidence {
    pub fn parse(input: &str) -> Result<Self> {
        let mut rows = input.trim_start_matches('\u{feff}').lines();
        if rows.next() != Some("ruat-reference 1") {
            return Err("unsupported reference evidence version".into());
        }
        let mut source = None;
        let mut revision = None;
        let mut conditions = None;
        let mut tolerances = BTreeMap::new();
        for (row, line) in rows.enumerate() {
            if line.is_empty() {
                continue;
            }
            let invalid = || format!("invalid reference evidence row {}", row + 2);
            let (key, value) = line.split_once(' ').ok_or_else(invalid)?;
            let value = value.trim();
            if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
                return Err(invalid());
            }
            match key {
                "source" if source.is_none() => source = Some(value.to_owned()),
                "revision" if revision.is_none() => revision = Some(value.to_owned()),
                "conditions" if conditions.is_none() => conditions = Some(value.to_owned()),
                "tolerance" => {
                    let vals: Vec<_> = value.split_ascii_whitespace().collect();
                    let [name, abs, rel] = vals.as_slice() else {
                        return Err(invalid());
                    };
                    let (abs, rel) = (crate::number(abs)?, crate::number(rel)?);
                    crate::validation::Tolerance::new(abs, rel)?;
                    if !crate::identifier(name)
                        || tolerances.len() >= crate::limits::CHANNELS
                        || tolerances.insert(name.to_string(), (abs, rel)).is_some()
                    {
                        return Err(invalid());
                    }
                }
                _ => return Err(invalid()),
            }
        }
        if tolerances.is_empty() {
            return Err("reference evidence requires channel-specific tolerances".into());
        }
        Ok(Self {
            source: source.ok_or("missing reference source")?,
            revision: revision.ok_or("missing reference revision")?,
            conditions: conditions.ok_or("missing reference conditions")?,
            tolerances,
        })
    }
    pub fn json(&self) -> String {
        format!(
            r#"{{"source":{},"revision":{},"conditions":{},"independence":"declared_by_author","audit":"not_verified"}}"#,
            quote(&self.source),
            quote(&self.revision),
            quote(&self.conditions)
        )
    }
}

pub struct Reference {
    waves: Waveforms,
    evidence: Evidence,
}
impl Reference {
    pub fn parse(csv: &str, meta: &str) -> Result<Self> {
        let waves = Waveforms::parse_csv(csv.trim_start_matches('\u{feff}'))?;
        let evidence = Evidence::parse(meta)?;
        if evidence.tolerances.len() != waves.channels().len()
            || waves
                .channels()
                .iter()
                .any(|ch| !evidence.tolerances.contains_key(&ch.name))
        {
            return Err("reference evidence requires exactly one tolerance per channel".into());
        }
        Ok(Self { waves, evidence })
    }
    pub fn evidence(&self) -> &Evidence {
        &self.evidence
    }
    pub fn compare(&self, actual: &Waveforms) -> CheckReport {
        match self.checked(actual) {
            Ok(rows) => {
                let status = if rows.iter().any(|r| r.metrics.failures > 0) {
                    ReferenceStatus::Fail
                } else {
                    ReferenceStatus::Pass
                };
                CheckReport {
                    status,
                    rows,
                    message: None,
                    evidence: Some(self.evidence.json()),
                }
            }
            Err(e) => CheckReport {
                status: ReferenceStatus::Error,
                rows: vec![],
                message: Some(e),
                evidence: Some(self.evidence.json()),
            },
        }
    }
    fn checked(&self, actual: &Waveforms) -> Result<Vec<ChannelCheck>> {
        if actual.time() != self.waves.time() {
            return Err("reference time axis mismatch; no implicit resampling".into());
        }
        if actual.channels().len() != self.waves.channels().len() {
            return Err("reference channel count mismatch".into());
        }
        self.waves
            .channels()
            .iter()
            .map(|ref_ch| {
                let act = actual.signal(&ref_ch.name)?;
                if act.unit() != ref_ch.unit {
                    return Err(format!("reference unit differs for {}", ref_ch.name));
                }
                let (abs, rel) = self.evidence.tolerances[&ref_ch.name];
                let metrics = crate::validation::Tolerance::new(abs, rel)?
                    .compare(act.values(), &ref_ch.values)?;
                Ok(ChannelCheck {
                    name: ref_ch.name.clone(),
                    unit: ref_ch.unit.clone(),
                    samples: ref_ch.values.len(),
                    abs,
                    rel,
                    metrics,
                })
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceStatus {
    Unchecked,
    Pass,
    Fail,
    Error,
}
impl ReferenceStatus {
    pub fn name(self) -> &'static str {
        match self {
            Self::Unchecked => "unchecked",
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Error => "error",
        }
    }
}

#[derive(Debug)]
pub struct ChannelCheck {
    pub name: String,
    pub unit: String,
    pub samples: usize,
    pub abs: f64,
    pub rel: f64,
    pub metrics: crate::validation::Metrics,
}

#[derive(Debug)]
pub struct CheckReport {
    pub status: ReferenceStatus,
    pub rows: Vec<ChannelCheck>,
    pub message: Option<String>,
    evidence: Option<String>,
}
impl CheckReport {
    pub fn unchecked() -> Self {
        Self {
            status: ReferenceStatus::Unchecked,
            rows: vec![],
            message: None,
            evidence: None,
        }
    }
    pub fn json(&self) -> String {
        let rows=self.rows.iter().map(|r|format!(
            r#"{{"name":{},"unit":{},"samples":{},"abs_tol":{},"rel_tol":{},"max_abs":{},"rms":{},"failures":{},"first_failure":{}}}"#,
            quote(&r.name),quote(&r.unit),r.samples,r.abs,r.rel,r.metrics.max_abs,r.metrics.rms,r.metrics.failures,
            r.metrics.first_failure.map_or_else(||"null".into(),|v|v.to_string())
        )).collect::<Vec<_>>().join(",");
        let message = self
            .message
            .as_ref()
            .map_or_else(|| "null".into(), |v| quote(v));
        format!(
            r#"{{"status":{},"evidence":{},"message":{message},"channels":[{rows}]}}"#,
            quote(self.status.name()),
            self.evidence.as_deref().unwrap_or("null")
        )
    }
}
