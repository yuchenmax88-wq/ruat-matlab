//! Parse an ordered project and check quantities before running the solver.
use crate::expression::{Names, Program, Slot};
use crate::{
    Catalog,
    units::{SECOND, Unit},
};
use crate::{Result, identifier, number};

#[derive(Debug)]
pub(crate) struct State {
    pub index: usize,
    pub rate: Option<usize>,
    pub name: String,
}

#[derive(Debug)]
pub(crate) struct Observation {
    pub name: String,
    pub index: usize,
    pub unit: String,
    pub display: Unit,
}

#[derive(Debug)]
pub(crate) struct Expected {
    pub channel: usize,
    pub sample: usize,
    pub value: f64,
    pub tolerance: f64,
}
#[derive(Debug, Clone)]
pub struct Binding {
    pub(crate) index: usize,
    pub provenance: Option<crate::catalog::Provenance>,
    pub name: String,
    pub id: String,
    pub value: f64,
    pub unit: String,
    pub source: String,
}

#[derive(Debug, Default)]
pub struct Model {
    pub(crate) dt: f64,
    pub(crate) steps: usize,
    pub(crate) program: Program,
    pub(crate) states: Vec<State>,
    pub(crate) traces: Vec<Observation>,
    pub(crate) targets: Vec<Expected>,
    pub(crate) bindings: Vec<Binding>,
}

fn bind(names: &mut Names, name: &str, value: Slot) -> Result<()> {
    if !identifier(name) {
        return Err(format!("bad identifier {name}"));
    }
    if names.insert(name.into(), value).is_some() {
        return Err(format!("duplicate variable {name}"));
    }
    Ok(())
}

impl Model {
    pub fn parse(catalog: &Catalog, text: &str) -> Result<Self> {
        let mut model = Self::default();
        let mut names = Names::new();
        bind(&mut names, "t", model.program.push(0., SECOND))?;
        let mut lines = text
            .trim_start_matches('\u{feff}')
            .lines()
            .enumerate()
            .map(|(i, s)| (i + 1, s.split('#').next().unwrap_or("").trim()))
            .filter(|(_, s)| !s.is_empty());
        if lines.next().map(|(_, s)| s) != Some("ruat 1") {
            return Err("project must begin with ruat 1".into());
        }
        for (line, s) in lines {
            if s.len() > 640 || model.program.initial.len() > 2048 || model.targets.len() >= 512 {
                return Err("project too large".into());
            }
            model
                .statement(catalog, &mut names, s, line)
                .map_err(|e| format!("line {line}: {e}"))?;
        }
        if model.steps == 0 || model.states.is_empty() || model.traces.is_empty() {
            return Err("need step, state and trace".into());
        }
        for st in &model.states {
            if st.rate.is_none() {
                return Err(format!("missing rate for {}", st.name));
            }
        }
        if model.targets.iter().any(|v| v.sample > model.steps) {
            return Err("check beyond final step".into());
        }
        if model.traces.len() > crate::limits::CHANNELS
            || model.states.len() > 64
            || (model.program.initial.len() + 1) > crate::limits::MODEL_WORK / model.steps
        {
            return Err("simulation exceeds phase 1 resource limits".into());
        }
        Ok(model)
    }

    fn statement(&mut self, db: &Catalog, names: &mut Names, s: &str, line: usize) -> Result<()> {
        let (head, expr) = s.split_once('=').map_or((s, None), |(h, e)| (h, Some(e)));
        let words: Vec<_> = head.split_whitespace().collect();
        match (words.as_slice(), expr) {
            (["step", h, n], None) if self.steps == 0 => {
                self.dt = number(h)?;
                self.steps = n.parse().map_err(|_| "invalid step count")?;
                if !(1e-15..=1e9).contains(&self.dt)
                    || !(1..crate::limits::SAMPLES).contains(&self.steps)
                {
                    return Err("step or count out of range".into());
                }
            }
            (["use", name, id], None) => {
                let part =
                    db.0.get(*id)
                        .ok_or_else(|| format!("no catalog entry {id}"))?;
                let input = self
                    .program
                    .push(Unit::parse(&part.symbol)?.to_si(part.value)?, part.unit);
                bind(names, name, input)?;
                self.bindings.push(Binding {
                    index: input.index,
                    provenance: part.provenance.clone(),
                    name: name.to_string(),
                    id: id.to_string(),
                    value: part.value,
                    unit: part.symbol.clone(),
                    source: part.source.clone(),
                });
            }
            (["state", name, raw, unit], None) => {
                let u = Unit::parse(unit)?;
                let slot = self.program.push(u.to_si(number(raw)?)?, u.dimension);
                bind(names, name, slot)?;
                self.states.push(State {
                    name: name.to_string(),
                    index: slot.index,
                    rate: None,
                });
            }
            (["let", name], Some(rhs)) => {
                let val = self.program.compile(rhs, names, line)?;
                bind(names, name, val)?;
            }
            (["rate", name], Some(rhs)) => {
                let st = self
                    .states
                    .iter_mut()
                    .find(|st| st.name == *name)
                    .ok_or_else(|| format!("{name} is not a state"))?;
                if st.rate.is_some() {
                    return Err(format!("repeated rate for {name}"));
                }
                let value = self.program.compile(rhs, names, line)?;
                let wanted = names[*name].unit.combine(SECOND, b'/')?;
                if wanted != value.unit {
                    return Err(format!("unit mismatch in rate of {name}"));
                }
                st.rate = Some(value.index);
            }
            (["trace", name, unit], None) => {
                let val = names
                    .get(*name)
                    .ok_or_else(|| format!("unknown variable {name}"))?;
                let display = Unit::parse(unit)?;
                if val.unit != display.dimension {
                    return Err(format!("unit mismatch in trace {name}"));
                }
                if self.traces.iter().any(|tr| tr.name == *name) {
                    return Err(format!("duplicate trace {name}"));
                }
                self.traces.push(Observation {
                    name: name.to_string(),
                    unit: unit.to_string(),
                    display,
                    index: val.index,
                })
            }
            (["check", name, index, expected, tol], None) => {
                let channel = self
                    .traces
                    .iter()
                    .position(|tr| tr.name == *name)
                    .ok_or_else(|| format!("trace {name} before checking it"))?;
                let sample = index.parse().map_err(|_| "invalid check index")?;
                let tolerance = number(tol)?;
                if tolerance < 0. {
                    return Err("negative tolerance".into());
                }
                self.targets.push(Expected {
                    channel,
                    sample,
                    value: number(expected)?,
                    tolerance,
                });
            }
            _ => return Err(format!("invalid or repeated statement {s}")),
        }
        Ok(())
    }
}
