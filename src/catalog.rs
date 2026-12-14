use crate::{Result, identifier, number};
use std::collections::BTreeMap;

/// Exponents of volts, amperes and seconds. Compiler checks dimensions before integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unit(pub [i16; 3]);
pub(crate) const SECOND: Unit = Unit([0, 0, 1]);
impl Unit {
    pub fn read(s: &str) -> Result<Self> {
        Ok(Self(match s {
            "1" => [0, 0, 0],
            "s" => [0, 0, 1],
            "V" => [1, 0, 0],
            "A" => [0, 1, 0],
            "ohm" => [1, -1, 0],
            "F" => [-1, 1, 1],
            "H" => [1, -1, 1],
            "W" => [1, 1, 0],
            "Hz" => [0, 0, -1],
            _ => return Err(format!("unknown unit {s}")),
        }))
    }
    pub fn combine(self, rhs: Self, op: u8) -> Result<Self> {
        match op {
            b'+' | b'-' if self == rhs => Ok(self),
            b'+' | b'-' => Err("addition/subtraction requires matching units".into()),
            b'*' | b'/' => {
                let sign = if op == b'*' { 1 } else { -1 };
                let dims = std::array::from_fn(|i| self.0[i] + sign * rhs.0[i]);
                if dims.iter().any(|d| d.abs() > 64) {
                    return Err("unit exponent exceeds limit".into());
                }
                Ok(Self(dims))
            }
            _ => Err("unknown operator".into()),
        }
    }
}

pub(crate) fn validate_value(symbol: &str, value: f64) -> Result<()> {
    if !value.is_finite() {
        return Err("expected finite value".into());
    }
    if matches!(symbol, "ohm" | "F" | "H" | "s" | "Hz") && value <= 0.0 {
        return Err(format!("{symbol} must be positive"));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Provenance {
    pub record: String,
    pub review: String,
    pub conditions: String,
    pub audit: Option<(String, String)>,
}
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub provenance: Option<Provenance>,
    pub value: f64,
    pub unit: Unit,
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
            let unit = Unit::read(symbol).map_err(|e| format!("catalog row {row}: {e}"))?;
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
