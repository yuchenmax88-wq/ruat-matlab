//! Ideal DC meters: high-impedance observations or explicit zero-V branches.
use super::{Result, finite, name, quote};
use std::{collections::BTreeMap, fmt::Write as _};

pub(super) const LIMIT: usize = 16;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Voltage,
    Current,
}

#[derive(Debug)]
pub(super) struct Probe {
    pub(super) ends: [String; 2],
    kind: Kind,
}

impl Probe {
    pub(super) fn parse(kind: &str, label: &str, from: &str, to: &str) -> Result<Self> {
        let kind = match kind {
            "voltage-sensor" => Kind::Voltage,
            "current-sensor" => Kind::Current,
            _ => return Err("P_SYNTAX unsupported sensor statement".into()),
        };
        if from == to {
            return Err(format!("P_PORT {label}: identical sensor terminals"));
        }
        Ok(Self {
            ends: [name(from)?, name(to)?],
            kind,
        })
    }

    pub(super) fn is_current(&self) -> bool {
        matches!(self.kind, Kind::Current)
    }
}

pub(super) struct Observation<'a> {
    label: &'a str,
    probe: &'a Probe,
    value: f64,
}

pub(super) fn observe(
    probes: &BTreeMap<String, Probe>,
    voltage: impl Fn(&str) -> Option<f64>,
    current: impl Fn(&str) -> Option<f64>,
) -> Result<Vec<Observation<'_>>> {
    probes
        .iter()
        .map(|(label, probe)| {
            let value = if probe.is_current() {
                current(label)
                    .ok_or_else(|| format!("P_SENSOR_MNA missing current-meter branch {label}"))?
            } else {
                let read = |node| {
                    voltage(node).ok_or_else(|| {
                        format!("P_SENSOR_MNA {label}: missing observed node {node}")
                    })
                };
                finite(
                    read(&probe.ends[0])? - read(&probe.ends[1])?,
                    "voltage-sensor observation",
                )?
            };
            Ok(Observation {
                label,
                probe,
                value,
            })
        })
        .collect()
}

pub(super) fn append_audit(out: &mut String, time: f64, observations: &[Observation<'_>]) {
    for o in observations {
        if !o.probe.is_current() {
            let [from, to] = &o.probe.ends;
            let _ = writeln!(out, "{time},sensor,{},{from},{to},{},0,0", o.label, o.value);
        }
    }
}

pub(super) fn json(observations: &[Observation<'_>]) -> String {
    let fields = observations
        .iter()
        .map(|o| {
            let (kind, unit) = if o.probe.is_current() {
                ("current", "A")
            } else {
                ("voltage", "V")
            };
            let [from, to] = &o.probe.ends;
            format!(
                r#"{}:{{"kind":"{kind}","from":{},"to":{},"unit":"{unit}","value":{}}}"#,
                quote(o.label),
                quote(from),
                quote(to),
                o.value
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#""sensors":{{{fields}}},"#)
}
