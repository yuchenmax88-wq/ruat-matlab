//! Versioned signal graphs. Parsing resolves every input to an immutable
//! output slot and orders direct dependencies; execution owns all state.
mod blocks;
#[cfg(test)]
mod numerics;
mod properties;
mod runtime;
#[cfg(test)]
mod tests;

pub use crate::units::Kind;
use crate::{
    Dimension, Numeric, Result, Unit, Waveforms,
    control::{Pid, StateSpace, Transfer},
    diagnostic::SourceDiagnostic,
    identifier, limits, number,
    ode::Solver,
    units::{ONE, SECOND},
};
use blocks::Op;
pub use properties::{GainParameter, GainPatch};
pub use runtime::{
    BoundaryKind, Event, GraphRun, GraphSession, ObservableBoundary, SessionChannel, SessionStatus,
};
use std::collections::BTreeMap;

pub const GRAPH_LIMIT: usize = 256 * 1024;
const WIDTH: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port {
    pub dimension: Dimension,
    pub kind: Kind,
    pub width: usize,
}
impl Port {
    pub fn real(symbol: &str) -> Result<Self> {
        let unit = Unit::parse(symbol)?;
        let kind = unit.kind;
        Ok(Self {
            dimension: unit.dimension,
            kind,
            width: 1,
        })
    }
    pub fn scalar_si(self, value: &Numeric, symbol: &str) -> Result<f64> {
        if Self::real(symbol)? != self {
            return Err("G_TYPE expected a compatible real scalar unit".into());
        }
        Unit::parse(symbol)?.to_si(value.scalar()?)
    }
    fn derived(dimension: Dimension) -> Self {
        Self {
            dimension,
            kind: Kind::Ordinary,
            width: 1,
        }
    }
    fn logic() -> Self {
        Self {
            kind: Kind::Boolean,
            ..Self::derived(ONE)
        }
    }
}

#[derive(Debug)]
pub struct Description {
    pub id: String,
    pub kind: String,
    pub unit: String,
    pub args: Vec<String>,
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
    pub direct: bool,
    pub period: Option<f64>,
    pub initial: Vec<f64>,
}
#[derive(Debug)]
struct Block {
    desc: Description,
    op: Op,
    unit: Unit,
    /// Offsets into the SI signal and continuous state arrays.
    output: usize,
    state: usize,
    inputs: Vec<usize>,
}
#[derive(Debug)]
struct Guard {
    id: String,
    block: usize,
    rising: bool,
    threshold: f64,
    reset: f64,
}
#[derive(Debug)]
pub struct Graph {
    dt: f64,
    end: f64,
    method: Solver,
    blocks: Vec<Block>,
    order: Vec<usize>,
    states: Vec<f64>,
    slots: usize,
    sinks: Vec<usize>,
    guards: Vec<Guard>,
}
fn solver(s: &[&str]) -> Result<Solver> {
    let m = match s {
        ["rk4"] => Solver::Rk4,
        ["rk2"] => Solver::Rk2,
        ["euler"] => Solver::Euler,
        ["backward"] => Solver::Backward,
        ["bdf2"] => Solver::Bdf2,
        ["discrete"] => Solver::Discrete,
        ["rk45", a, r, l, h] => Solver::Rk45 {
            abs: number(a)?,
            rel: number(r)?,
            min: number(l)?,
            max: number(h)?,
        },
        _ => return Err("G_SOLVER invalid solver or options".into()),
    };
    m.validate()?;
    Ok(m)
}
fn endpoint(name: &str, ids: &BTreeMap<String, usize>) -> Result<(usize, usize)> {
    let (id, p) = name.split_once('.').unwrap_or((name, "0"));
    let i = *ids
        .get(id)
        .ok_or_else(|| format!("G_PORT unknown block {name}"))?;
    let p = p
        .parse()
        .map_err(|_| format!("G_PORT invalid port {name}"))?;
    Ok((i, p))
}
// Tokens are slices of this same physical line. Using substring provenance,
// not text search, distinguishes repeated tokens and preserves indentation.
fn source_column(raw: &str, token: &str) -> usize {
    let offset = token.as_ptr() as usize - raw.as_ptr() as usize;
    raw[..offset].chars().count() + 1
}
/// Follow only unfinished predecessors. The prefix before the repeated
/// vertex may be an innocent downstream consumer and is not part of the loop.
fn schedule(blocks: &[Block], sources: &[Vec<(usize, usize)>]) -> Result<Vec<usize>> {
    let mut done = vec![false; blocks.len()];
    let mut order = Vec::new();
    while order.len() < blocks.len() {
        if let Some(i) = (0..blocks.len()).find(|&i| {
            !done[i] && (!blocks[i].desc.direct || sources[i].iter().all(|&(j, _)| done[j]))
        }) {
            done[i] = true;
            order.push(i);
        } else {
            let mut i = done.iter().position(|v| !*v).ok_or("G_PLAN missing node")?;
            let mut path = Vec::new();
            let mut edges = Vec::new();
            loop {
                if let Some(p) = path.iter().position(|&j| j == i) {
                    return Err(format!("G_LOOP algebraic loop: {}", edges[p..].join(", ")));
                }
                path.push(i);
                let (d, &(src, p)) = sources[i]
                    .iter()
                    .enumerate()
                    .find(|&(_, &(j, _))| !done[j])
                    .ok_or("G_PLAN missing predecessor")?;
                edges.push(format!(
                    "{}.{} -> {}.{}",
                    blocks[src].desc.id, p, blocks[i].desc.id, d
                ));
                i = src;
            }
        }
    }
    Ok(order)
}

// A block's declared arity does not depend on its neighbors or the solver.
pub(crate) fn declared_port_counts(
    id: &str,
    kind: &str,
    unit: &str,
    args: &[&str],
) -> Result<(usize, usize)> {
    let block = Block::new(id, kind, unit, args)?;
    Ok((block.desc.inputs.len(), block.desc.outputs.len()))
}

/// Reuse the compiler's primitive port declaration without inventing a
/// second unit/type/arity table for composite editors.
pub(crate) fn declared_port(
    id: &str,
    kind: &str,
    unit: &str,
    args: &[&str],
    output: bool,
    index: usize,
) -> Result<Port> {
    let block = Block::new(id, kind, unit, args)?;
    let ports = if output {
        &block.desc.outputs
    } else {
        &block.desc.inputs
    };
    ports
        .get(index)
        .copied()
        .ok_or_else(|| "G_PORT primitive port index out of range".into())
}

impl Graph {
    /// The runtime waveform sinks in exactly the order GraphSession emits them.
    pub fn waveform_descriptions(&self) -> impl Iterator<Item = &Description> {
        self.sinks.iter().map(|&i| &self.blocks[i].desc)
    }
    pub fn blocks(&self) -> impl Iterator<Item = &Description> {
        self.order.iter().map(|&i| &self.blocks[i].desc)
    }
    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_source(text).map_err(|issue| issue.detail)
    }

    pub(crate) fn parse_source(text: &str) -> std::result::Result<Self, SourceDiagnostic> {
        Self::parse_source_impl(text, None)
    }

    fn parse_source_impl(
        text: &str,
        mut gains: Option<&mut Vec<GainParameter>>,
    ) -> std::result::Result<Self, SourceDiagnostic> {
        if text.len() > GRAPH_LIMIT {
            return Err("G_LIMIT graph too large".into());
        }
        let mut lines = text
            .trim_start_matches('\u{feff}')
            .lines()
            .enumerate()
            .map(|(i, raw)| (i + 1, raw, raw.split('#').next().unwrap_or_default().trim()))
            .filter(|(_, _, l)| !l.is_empty());
        if lines.next().map(|(_, _, l)| l) != Some("ruat-graph 1") {
            return Err("G_VERSION expected ruat-graph 1".into());
        }
        let mut time = None;
        let mut method = None;
        let mut nodes = BTreeMap::new();
        let mut wires = Vec::new();
        let mut events = BTreeMap::new();
        for (line, raw, s) in lines {
            if s.len() > 4096 {
                return Err(SourceDiagnostic::new(
                    format!("G_LIMIT line {line} too long"),
                    Some(line),
                    None,
                ));
            }
            let fields: Vec<_> = s.split_whitespace().collect();
            let mut column = None;
            let mut parse = || -> Result<()> {
                match fields.as_slice() {
                    ["time", dt, end] if time.is_none() => {
                        let mut parse_number = |token: &str| {
                            number(token).inspect_err(|_| column = Some(source_column(raw, token)))
                        };
                        time = Some((parse_number(dt)?, parse_number(end)?));
                    }
                    ["solver", opts @ ..] if method.is_none() => {
                        method = Some(solver(opts)?);
                    }
                    ["block", id, k, u, args @ ..] if identifier(id) && nodes.len() < 512 => {
                        let b =
                            Block::new(id, k, u, args).map_err(|e| format!("G_BLOCK {id}: {e}"))?;
                        if let Some(properties) = gains.as_deref_mut()
                            && matches!(&b.op, Op::Gain(_))
                        {
                            properties
                                .push(GainParameter::located(text, raw, line, &b.desc, args)?);
                        }
                        if nodes.insert(id.to_string(), b).is_some() {
                            column = Some(source_column(raw, id));
                            return Err(format!("G_ID duplicate block {id}"));
                        }
                    }
                    ["wire", a, b] if wires.len() < 4096 => {
                        wires.push((line, *a, *b, source_column(raw, a), source_column(raw, b)));
                    }
                    ["event", name, id, dir, v, reset] if identifier(name) && events.len() < 64 => {
                        if events
                            .insert(name.to_string(), (*id, *dir, number(v)?, number(reset)?))
                            .is_some()
                        {
                            return Err(format!("duplicate event {name}"));
                        }
                    }
                    _ => return Err("G_SYNTAX invalid, repeated or oversized statement".into()),
                }
                Ok(())
            };

            parse().map_err(|e| {
                SourceDiagnostic::new(format!("line {line}: {e}"), Some(line), column)
            })?;
        }
        let (dt, end) = time.ok_or("G_TIME missing time DT END")?;
        if dt <= 0. || end < 0. || end / dt >= limits::SAMPLES as f64 {
            return Err("G_TIME invalid time or sample limit".into());
        }
        let method = method.unwrap_or(Solver::Rk4);
        let ids: BTreeMap<_, _> = nodes
            .keys()
            .enumerate()
            .map(|(i, id)| (id.clone(), i))
            .collect();
        let mut blocks: Vec<_> = nodes.into_values().collect();
        let mut states = Vec::new();
        let mut sinks = Vec::new();
        let mut slots = 0;
        let mut sources = Vec::new();
        for (i, b) in blocks.iter_mut().enumerate() {
            b.output = slots;
            b.state = states.len();
            slots += b.desc.outputs.iter().map(|p| p.width).sum::<usize>().max(1);
            if b.op.continuous() {
                states.extend(&b.desc.initial);
            }
            if matches!(b.op, Op::Sink) {
                sinks.push(i);
            }
            sources.push(vec![(usize::MAX, 0); b.desc.inputs.len()]);
        }
        for (line, a, b, start_column, end_column) in wires {
            let context = |e: String, column| {
                SourceDiagnostic::new(format!("line {line} {a} -> {b}: {e}"), Some(line), column)
            };
            let (i, p) = endpoint(a, &ids).map_err(|e| context(e, Some(start_column)))?;
            let (j, q) = endpoint(b, &ids).map_err(|e| context(e, Some(end_column)))?;
            let out = blocks[i]
                .desc
                .outputs
                .get(p)
                .ok_or_else(|| context("G_PORT invalid output".into(), Some(start_column)))?;
            let input = blocks[j]
                .desc
                .inputs
                .get(q)
                .ok_or_else(|| context("G_PORT invalid input".into(), Some(end_column)))?;
            if out != input {
                return Err(context(
                    format!("G_TYPE incompatible ports {out:?} != {input:?}"),
                    None,
                ));
            }
            if sources[j][q].0 != usize::MAX {
                return Err(context(
                    "G_DRIVER duplicate driver".into(),
                    Some(end_column),
                ));
            }
            sources[j][q] = (i, p);
            // Multiple outputs are scalar (demux). A vector always starts at output 0.
            blocks[j].inputs[q] = blocks[i].output + p;
        }
        for (i, ports) in sources.iter().enumerate() {
            if let Some(p) = ports.iter().position(|&(j, _)| j == usize::MAX) {
                return Err(
                    format!("G_MISSING unconnected input {}.{p}", blocks[i].desc.id).into(),
                );
            }
        }
        let order = schedule(&blocks, &sources)?;
        if sinks.is_empty() || sinks.len() > limits::CHANNELS || states.len() > 64 {
            return Err("G_LIMIT need 1..12 outputs and <=64 states".into());
        }
        if !states.is_empty() && method == Solver::Discrete {
            return Err("G_SOLVER continuous states with discrete solver".into());
        }
        let mut guards = Vec::new();
        for (id, (target, dir, v, r)) in events {
            let &block = ids
                .get(target)
                .ok_or_else(|| format!("G_EVENT {id}: missing {target}"))?;
            let b = &blocks[block];
            if !matches!(b.op, Op::Integrator) || !matches!(dir, "rising" | "falling") || (v == r) {
                return Err(format!(
                    "G_EVENT {id}: expected integrator, direction and distinct reset"
                )
                .into());
            }
            guards.push(Guard {
                id,
                block,
                rising: dir == "rising",
                threshold: b.unit.to_si(v)?,
                reset: b.unit.to_si(r)?,
            });
        }
        Ok(Self {
            dt,
            end,
            method,
            blocks,
            order,
            states,
            slots,
            sinks,
            guards,
        })
    }
}
