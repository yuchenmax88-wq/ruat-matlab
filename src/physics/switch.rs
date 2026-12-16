//! Authored fixed-state ideal DC branches. No schedule or event state.
use super::{Result, name, quote};
use std::collections::BTreeMap;

pub(super) const LIMIT: usize = 16;

#[derive(Debug)]
enum State {
    Open,
    Closed,
}

#[derive(Debug)]
pub(super) struct Switch {
    pub(super) ends: [String; 2],
    state: State,
}

impl Switch {
    pub(super) fn parse(label: &str, from: &str, to: &str, state: &str) -> Result<Self> {
        let state = match state {
            "open" => State::Open,
            "closed" => State::Closed,
            _ => {
                return Err(format!(
                    "P_SWITCH_STATE {label}: expected literal open or closed"
                ));
            }
        };
        if from == to {
            return Err(format!("P_PORT {label}: identical switch terminals"));
        }
        Ok(Self {
            ends: [name(from)?, name(to)?],
            state,
        })
    }

    pub(super) fn is_closed(&self) -> bool {
        matches!(self.state, State::Closed)
    }
}

pub(super) fn json(switches: &BTreeMap<String, Switch>) -> String {
    let fields = switches
        .iter()
        .map(|(tag, device)| {
            let [from, to] = &device.ends;
            let state = if device.is_closed() { "closed" } else { "open" };
            format!(
                r#"{}:{{"state":"{state}","from":{},"to":{}}}"#,
                quote(tag),
                quote(from),
                quote(to)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#""switches":{{{fields}}},"#)
}
