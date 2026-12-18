//! One bounded static DC solve. Voltage controls observe without loading;
//! current controls read the existing physical current-meter MNA unknown.
use super::{
    AUDIT_BYTES, AUDIT_ROWS, Element, Physics, PhysicsRun, Result, SOURCE_LIMIT, Trace, Waveforms,
    finite, grid, mul, name, quote, si,
};
use super::{sensor, switch};
use crate::Matrix;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

#[derive(Debug)]
enum Law {
    Vcvs([String; 2]),
    Vccs([String; 2]),
    Ccvs(String),
    Cccs(String),
}

impl Law {
    fn unit(&self) -> &'static str {
        match self {
            Self::Vcvs(_) | Self::Cccs(_) => "1",
            Self::Vccs(_) => "S",
            Self::Ccvs(_) => "ohm",
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Vcvs(_) => "vcvs",
            Self::Vccs(_) => "vccs",
            Self::Ccvs(_) => "ccvs",
            Self::Cccs(_) => "cccs",
        }
    }
}

#[derive(Debug)]
pub(super) struct Control {
    out: [String; 2],
    law: Law,
    gain: f64,
}

pub(super) struct VccsTerminals<'a> {
    pub(super) output: [&'a str; 2],
    pub(super) sense: [&'a str; 2],
    pub(super) gain: f64,
}

impl Control {
    pub(super) fn vccs_terminals(&self) -> Option<VccsTerminals<'_>> {
        let Law::Vccs(sense) = &self.law else {
            return None;
        };
        Some(VccsTerminals {
            output: self.out.each_ref().map(String::as_str),
            sense: sense.each_ref().map(String::as_str),
            gain: self.gain,
        })
    }

    pub(super) fn parse(
        operation: &str,
        key: &str,
        out: [&str; 2],
        sense: [&str; 2],
        value: &str,
        unit: &str,
    ) -> Result<Self> {
        let voltage_output = match operation {
            "voltage-controlled-voltage" if unit == "1" => true,
            "voltage-controlled-current"
                if unit.ends_with('S') && !unit.contains(['*', '/', '^']) =>
            {
                false
            }
            _ => {
                return Err(format!(
                    "P_UNIT {key}: use literal 1 for voltage gain or direct Siemens for transconductance"
                ));
            }
        };
        if out[0] == out[1] {
            return Err(format!("P_PORT {key}: identical output terminals"));
        }
        if sense[0] == sense[1] {
            return Err(format!("P_PORT {key}: identical control terminals"));
        }
        let out = [name(out[0])?, name(out[1])?];
        let sense = [name(sense[0])?, name(sense[1])?];
        let law = if voltage_output {
            Law::Vcvs(sense)
        } else {
            Law::Vccs(sense)
        };
        let gain = si(value, unit, law.unit())?;
        Ok(Self { out, law, gain })
    }

    pub(super) fn parse_current(
        operation: &str,
        key: &str,
        out: [&str; 2],
        meter: &str,
        value: &str,
        unit: &str,
    ) -> Result<Self> {
        let voltage_output = match (operation, unit) {
            ("current-controlled-current", "1") => false,
            ("current-controlled-voltage", "ohm") => true,
            _ => {
                return Err(format!(
                    "P_UNIT {key}: use literal 1 for current gain or literal ohm for transresistance"
                ));
            }
        };
        if out[0] == out[1] {
            return Err(format!("P_PORT {key}: identical output terminals"));
        }
        let out = [name(out[0])?, name(out[1])?];
        let meter = name(meter)?;
        let law = if voltage_output {
            Law::Ccvs(meter)
        } else {
            Law::Cccs(meter)
        };
        let gain = si(value, unit, law.unit())?;
        Ok(Self { out, law, gain })
    }
}

fn has_current_control(model: &Physics) -> bool {
    model
        .controls
        .values()
        .any(|c| matches!(c.law, Law::Ccvs(_) | Law::Cccs(_)))
}

pub(super) fn validate(model: &Physics) -> Result<()> {
    let ground = model
        .ground
        .as_deref()
        .ok_or("P_GROUND missing electrical reference")?;
    if model.timing.is_none() {
        return Err("P_TIME missing time declaration".into());
    }
    if model.nodes.is_empty() {
        return Err("P_LIMIT need at least one non-reference node".into());
    }
    if model.nodes.contains(ground) {
        return Err(format!("P_ID ground {ground} is also declared as a node"));
    }
    let port = |branch: &str, terminal: &str| {
        if terminal == ground || model.nodes.contains(terminal) {
            Ok(())
        } else {
            Err(format!(
                "P_PORT {branch}: unknown electrical terminal {terminal}"
            ))
        }
    };
    let current_controlled = has_current_control(model);
    if current_controlled && let Some((label, _)) = model.switches.first_key_value() {
        return Err(format!(
            "P_CURRENT_CONTROL_TOPOLOGY {label}: current-controlled DC does not admit switches"
        ));
    }
    let switched = !model.switches.is_empty();
    let instrumented = !model.sensors.is_empty();
    let topology = if current_controlled {
        "P_CURRENT_CONTROL_TOPOLOGY"
    } else if switched {
        "P_SWITCH_TOPOLOGY"
    } else if instrumented {
        "P_SENSOR_TOPOLOGY"
    } else {
        "P_CONTROL_TOPOLOGY"
    };
    let mut resistors = 0;
    let mut active = model.controls.len();
    let mut anchoring = Vec::new();
    for (label, branch) in &model.branches {
        port(label, &branch.from)?;
        port(label, &branch.to)?;
        match branch.device {
            Element::R(_) => resistors += 1,
            Element::V(_) => active += 1,
            _ => {
                if current_controlled {
                    return Err(format!(
                        "{topology} {label}: current-controlled DC requires fixed resistive DC without storage or sinusoidal sources"
                    ));
                }
                if switched {
                    return Err(format!(
                        "{topology} {label}: switches require fixed resistive DC without storage or sinusoidal sources"
                    ));
                }
                return Err(format!(
                    "{topology} {label}: controls require fixed resistive DC without storage or sinusoidal sources"
                ));
            }
        }
        anchoring.push((branch.from.as_str(), branch.to.as_str()));
    }
    for (label, control) in &model.controls {
        for terminal in &control.out {
            port(label, terminal)?;
        }
        match &control.law {
            Law::Vcvs(sense) | Law::Vccs(sense) => {
                for terminal in sense {
                    port(label, terminal)?;
                }
            }
            Law::Ccvs(meter) | Law::Cccs(meter) => {
                if !model
                    .sensors
                    .get(meter)
                    .is_some_and(sensor::Probe::is_current)
                {
                    return Err(format!(
                        "P_CURRENT_CONTROL_REFERENCE {label}: {meter} is not a declared current-sensor"
                    ));
                }
            }
        }
        if matches!(control.law, Law::Vcvs(_) | Law::Ccvs(_)) {
            anchoring.push((&control.out[0], &control.out[1]));
        }
    }
    for (label, probe) in &model.sensors {
        for terminal in &probe.ends {
            port(label, terminal)?;
        }
        if probe.is_current() {
            active += 1;
            anchoring.push((&probe.ends[0], &probe.ends[1]));
        }
    }
    for (label, state) in &model.switches {
        let [from, to] = &state.ends;
        port(label, from)?;
        port(label, to)?;
        if state.is_closed() {
            active += 1;
            anchoring.push((from, to));
        }
    }
    if active > SOURCE_LIMIT {
        if switched {
            return Err("P_LIMIT at most 16 independent, controlled, current-meter or closed-switch active branches".into());
        }
        if instrumented {
            return Err(
                "P_LIMIT at most 16 independent, controlled or current-meter active branches"
                    .into(),
            );
        }
        return Err(
            "P_LIMIT at most 16 independent or controlled active branches in controlled DC".into(),
        );
    }
    if resistors == 0 {
        if current_controlled {
            return Err("P_CURRENT_CONTROL_TOPOLOGY current-controlled DC requires a strictly positive fixed resistor".into());
        }
        if switched {
            return Err(
                "P_SWITCH_TOPOLOGY switched DC requires a strictly positive fixed resistor".into(),
            );
        }
        if instrumented {
            return Err(
                "P_SENSOR_TOPOLOGY instrumented DC requires a strictly positive fixed resistor"
                    .into(),
            );
        }
        return Err(
            "P_CONTROL_TOPOLOGY controlled DC requires a strictly positive fixed resistor".into(),
        );
    }
    // Sense inputs have no current and cannot provide a voltage reference.
    // A prescribed output current is not a voltage anchor either.
    let mut reached = BTreeSet::from([ground]);
    loop {
        let count = reached.len();
        for &(p, q) in &anchoring {
            if reached.contains(p) || reached.contains(q) {
                reached.extend([p, q]);
            }
        }
        if reached.len() == count {
            break;
        }
    }
    let floating = model
        .nodes
        .iter()
        .map(String::as_str)
        .filter(|n| !reached.contains(n))
        .collect::<Vec<_>>();
    if !floating.is_empty() {
        return Err(format!(
            "P_FLOATING no voltage reference path to {ground}: {}",
            floating.join(", ")
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Device<'a> {
    Resistor(f64),
    Fixed(f64),
    CurrentSensor,
    OpenSwitch,
    ClosedSwitch,
    Vcvs { sense: [usize; 2], gain: f64 },
    Vccs { sense: [usize; 2], gain: f64 },
    Ccvs { meter: &'a str, gain: f64 },
    Cccs { meter: &'a str, gain: f64 },
}

struct Link<'a> {
    out: [usize; 2],
    device: Device<'a>,
    current: Option<usize>,
}

fn oriented(ends: [usize; 2]) -> [(usize, f64); 2] {
    [(ends[0], 1.), (ends[1], -1.)]
}

fn stamp(a: &mut [f64], n: usize, i: usize, j: usize, change: f64) -> Result<()> {
    let index = i * n + j;
    a[index] = finite(a[index] + change, "controlled MNA stamp")?;
    Ok(())
}

fn checked_sum(sum: &mut f64, value: f64, label: &str) -> Result<()> {
    *sum = finite(*sum + value, label)?;
    Ok(())
}

fn scaled(value: f64, scale: f64) -> Result<f64> {
    let y = finite(value / scale, "controlled MNA row scaling")?;
    if y == 0. && value != 0. {
        return Err("P_NUMERIC controlled MNA row scaling underflows".into());
    }
    Ok(y)
}

fn normalized(a: &[f64], b: &[f64], n: usize) -> Result<(Vec<f64>, Vec<f64>)> {
    let mut x = a.to_vec();
    let mut y = b.to_vec();
    for (row, rhs) in x.chunks_exact_mut(n).zip(&mut y) {
        // Zero coefficient rows can be irreconcilable or dependent; leave
        // them intact for the diagnostic rank witness after a failed solve.
        let scale = row.iter().copied().map(f64::abs).fold(0., f64::max);
        if scale != 0. {
            for q in row {
                *q = scaled(*q, scale)?;
            }
            *rhs = scaled(*rhs, scale)?;
        }
    }
    Ok((x, y))
}

fn dot_witness(witness: &[f64], a: &[f64], label: &str) -> Result<(f64, f64)> {
    let (mut sum, mut budget) = (0., 0.);
    for (&x, &y) in witness.iter().zip(a) {
        let term = mul(x, y, label)?;
        checked_sum(&mut sum, term, label)?;
        checked_sum(&mut budget, term.abs(), label)?;
    }
    Ok((sum, budget))
}

// A rank diagnostic only. No unknowns from this elimination may ever enter
// the accepted operating point. Preserve the original normalized system so
// the candidate left dependencies can be tested against its actual rows.
fn rank_witness(a: &[f64], b: &[f64], n: usize) -> Result<Option<&'static str>> {
    let mut work = a.to_vec();
    let mut proof = vec![0.; n * n];
    let mut col = (0..n).collect::<Vec<_>>();
    for i in 0..n {
        proof[i * n + i] = 1.;
    }
    let roundoff = (8. * n as f64) * f64::EPSILON;
    let pivot_floor = 4. * roundoff;
    let mut rank = 0;
    while rank < n {
        let mut best = (0., rank, rank);
        for i in rank..n {
            for (j, &q) in col.iter().enumerate().skip(rank) {
                let p = work[i * n + q].abs();
                if p > best.0 {
                    best = (p, i, j);
                }
            }
        }
        if best.0 <= pivot_floor {
            break;
        }
        col.swap(rank, best.2);
        for q in 0..n {
            work.swap(rank * n + q, best.1 * n + q);
            proof.swap(rank * n + q, best.1 * n + q);
        }
        let k = col[rank];
        let pivot = work[rank * n + k];
        for i in rank + 1..n {
            let scale = finite(work[i * n + k] / pivot, "controlled rank row pivot")?;
            if scale == 0. {
                continue;
            }
            work[i * n + k] = 0.;
            for &q in &col[rank + 1..] {
                work[i * n + q] = finite(
                    work[i * n + q] - mul(scale, work[rank * n + q], "controlled rank update")?,
                    "controlled rank coefficient",
                )?;
            }
            for q in 0..n {
                proof[i * n + q] = finite(
                    proof[i * n + q] - mul(scale, proof[rank * n + q], "controlled rank witness")?,
                    "controlled rank proof",
                )?;
            }
        }
        rank += 1;
    }
    if rank == n {
        return Ok(None);
    }
    let mut compatible = true;
    let mut inconsistent = false;
    let mut column = vec![0.; n];
    for w in proof.chunks_exact(n).skip(rank) {
        for j in 0..n {
            for (x, row) in column.iter_mut().zip(a.chunks_exact(n)) {
                *x = row[j];
            }
            let (residual, scale) = dot_witness(w, &column, "controlled rank coefficient proof")?;
            if residual.abs() > roundoff * scale {
                return Ok(None);
            }
        }
        let (residual, scale) = dot_witness(w, b, "controlled augmented rank proof")?;
        if residual.abs() > 16. * roundoff * scale {
            inconsistent = true;
        } else if residual.abs() > roundoff * scale {
            compatible = false;
        }
    }
    Ok(if inconsistent {
        Some("inconsistent constraints")
    } else if compatible {
        Some("compatible but non-unique constraints")
    } else {
        None
    })
}

fn close_enough(actual: f64, target: f64, scale: f64, label: &str) -> Result<bool> {
    let error = finite(actual - target, label)?.abs();
    Ok(error <= 1e-14 + 1e-10 * scale)
}

struct Reading {
    p: usize,
    q: usize,
    v: f64,
    i: f64,
    power: f64,
}

struct Point<'a> {
    voltages: BTreeMap<&'a str, f64>,
    readings: BTreeMap<&'a str, Reading>,
    names: Vec<&'a str>,
    delivered: f64,
    heat: f64,
    max_kcl: f64,
    max_power: f64,
}

fn solve(model: &Physics) -> Result<Point<'_>> {
    let ground = model
        .ground
        .as_deref()
        .ok_or("P_GROUND missing electrical reference")?;
    let mut names = model.nodes.iter().map(String::as_str).collect::<Vec<_>>();
    let n = names.len();
    names.push(ground);
    let nodes = names
        .iter()
        .enumerate()
        .map(|(i, &x)| (x, i))
        .collect::<BTreeMap<_, _>>();
    let pair = |p: &str, q: &str| [nodes[p], nodes[q]];
    let mut links = BTreeMap::new();
    for (tag, branch) in &model.branches {
        let device = match branch.device {
            Element::R(r) => Device::Resistor(r),
            Element::V(v) => Device::Fixed(v),
            _ => return Err("P_CONTROL_TOPOLOGY only fixed R and ideal DC branches".into()),
        };
        links.insert(
            tag.as_str(),
            Link {
                out: pair(&branch.from, &branch.to),
                device,
                current: None,
            },
        );
    }
    for (tag, control) in &model.controls {
        let gain = control.gain;
        let device = match &control.law {
            Law::Vcvs(sense) => Device::Vcvs {
                sense: pair(&sense[0], &sense[1]),
                gain,
            },
            Law::Vccs(sense) => Device::Vccs {
                sense: pair(&sense[0], &sense[1]),
                gain,
            },
            Law::Ccvs(meter) => Device::Ccvs { meter, gain },
            Law::Cccs(meter) => Device::Cccs { meter, gain },
        };
        links.insert(
            tag.as_str(),
            Link {
                out: pair(&control.out[0], &control.out[1]),
                device,
                current: None,
            },
        );
    }
    for (tag, probe) in &model.sensors {
        if probe.is_current() {
            links.insert(
                tag.as_str(),
                Link {
                    out: pair(&probe.ends[0], &probe.ends[1]),
                    device: Device::CurrentSensor,
                    current: None,
                },
            );
        }
    }
    for (tag, state) in &model.switches {
        links.insert(
            tag.as_str(),
            Link {
                out: pair(&state.ends[0], &state.ends[1]),
                device: if state.is_closed() {
                    Device::ClosedSwitch
                } else {
                    Device::OpenSwitch
                },
                current: None,
            },
        );
    }
    let mut dim = n;
    for link in links.values_mut() {
        if matches!(
            link.device,
            Device::Fixed(_)
                | Device::Vcvs { .. }
                | Device::Ccvs { .. }
                | Device::CurrentSensor
                | Device::ClosedSwitch
        ) {
            link.current = Some(dim);
            dim += 1;
        }
    }
    let meter_column = |meter: &str| {
        links
            .get(meter)
            .filter(|link| matches!(link.device, Device::CurrentSensor))
            .and_then(|link| link.current)
            .ok_or_else(|| format!("P_CONTROL_MNA missing physical current-meter column {meter}"))
    };
    let mut a = vec![0.; dim * dim];
    let mut b = vec![0.; dim];
    for (&tag, link) in &links {
        let out = oriented(link.out);
        match link.device {
            Device::OpenSwitch => (), // No possible voltage constraint or current stamp.
            Device::Resistor(r) => {
                let g = finite(r.recip(), "resistor conductance")?;
                if g == 0. {
                    return Err(format!("P_NUMERIC resistor {tag} conductance underflows"));
                }
                for (i, s) in out {
                    for (j, t) in out {
                        if i < n && j < n {
                            stamp(&mut a, dim, i, j, s * t * g)?;
                        }
                    }
                }
            }
            Device::Vccs { sense, gain } => {
                for (i, s) in out {
                    for (j, t) in oriented(sense) {
                        if i < n && j < n {
                            stamp(&mut a, dim, i, j, s * t * gain)?;
                        }
                    }
                }
            }
            Device::Cccs { meter, gain } => {
                // Its output contributes to KCL at the existing measured
                // current's column. There is no added sensing stamp.
                let measured = meter_column(meter)?;
                for (i, polarity) in out {
                    if i < n {
                        stamp(&mut a, dim, i, measured, polarity * gain)?;
                    }
                }
            }
            Device::Fixed(_)
            | Device::Vcvs { .. }
            | Device::Ccvs { .. }
            | Device::CurrentSensor
            | Device::ClosedSwitch => {
                let branch = link
                    .current
                    .ok_or("P_CONTROL_MNA missing branch-current index")?;
                for (i, s) in out {
                    if i < n {
                        stamp(&mut a, dim, i, branch, s)?;
                        stamp(&mut a, dim, branch, i, s)?;
                    }
                }
                match link.device {
                    Device::Fixed(v) => b[branch] = v,
                    Device::CurrentSensor | Device::ClosedSwitch => (), // An explicit zero-volt constraint.
                    Device::Vcvs { sense, gain } => {
                        for (i, s) in oriented(sense) {
                            if i < n {
                                stamp(&mut a, dim, branch, i, -s * gain)?;
                            }
                        }
                    }
                    Device::Ccvs { meter, gain } => {
                        // V(out_from) - V(out_to) - Rm * I(meter) = 0.
                        stamp(&mut a, dim, branch, meter_column(meter)?, -gain)?;
                    }
                    _ => return Err("P_CONTROL_MNA missing voltage constraint".into()),
                }
            }
        }
    }
    let (equations, rhs) = normalized(&a, &b, dim)?;
    let (lhs, target) = (
        Matrix::new(dim, dim, equations.clone())?,
        Matrix::new(dim, 1, rhs.clone())?,
    );
    let solution = match lhs.solve(&target) {
        Ok(values) => values,
        Err(_) => {
            let cause = match rank_witness(&equations, &rhs, dim) {
                Ok(Some(cause)) => cause,
                Ok(None) | Err(_) => "ambiguous or ill-conditioned constraints",
            };
            let active = links
                .iter()
                .filter(|(_, link)| {
                    !matches!(link.device, Device::Resistor(_) | Device::OpenSwitch)
                })
                .map(|(&label, _)| label)
                .collect::<Vec<_>>()
                .join(", ");
            let code = if has_current_control(model) {
                "P_CURRENT_CONTROL_RANK"
            } else if !model.switches.is_empty() {
                "P_SWITCH_RANK"
            } else if model.sensors.is_empty() {
                "P_CONTROL_RANK"
            } else {
                "P_SENSOR_RANK"
            };
            return Err(format!("{code} {cause}; active branches: {active}"));
        }
    };
    let x = solution.values();
    if x.len() != dim {
        return Err("P_CONTROL_MNA invalid solution length".into());
    }
    for (row, &y) in a.chunks_exact(dim).zip(&b) {
        let (actual, terms) = dot_witness(row, x, "original controlled MNA row")?;
        if !close_enough(
            actual,
            y,
            finite(terms + y.abs(), "controlled MNA row scale")?,
            "controlled MNA residual",
        )? {
            return Err("P_CONTROL_MNA original equation residual exceeds bound".into());
        }
    }
    let voltage = |node: usize| if node == n { 0. } else { x[node] };
    let voltage_drop = |p, q| finite(voltage(p) - voltage(q), "oriented controlled voltage");
    let mut balance = vec![(0., 0.); n + 1];
    let mut readings = BTreeMap::new();
    let (mut delivered, mut heat, mut passive, mut power_scale) = (0., 0., 0., 0.);
    for (&tag, link) in &links {
        let [p, q] = link.out;
        let drop = voltage_drop(p, q)?;
        let mut required = None;
        let current = match link.device {
            Device::OpenSwitch => 0.,
            Device::ClosedSwitch => {
                required = Some(0.);
                x[link
                    .current
                    .ok_or("P_CONTROL_MNA missing closed-switch branch current")?]
            }
            Device::Resistor(r) => {
                let i = finite(drop / r, "fixed resistor current")?;
                if i == 0. && drop != 0. {
                    return Err(format!("P_NUMERIC resistor {tag} current underflows"));
                }
                checked_sum(
                    &mut heat,
                    mul(mul(r, i, "resistor RI")?, i, "resistor RI^2")?,
                    "resistor heat",
                )?;
                i
            }
            Device::Vccs {
                sense: [a, b],
                gain,
            } => mul(gain, voltage_drop(a, b)?, "controlled branch current")?,
            Device::Cccs { meter, gain } => mul(
                gain,
                x[meter_column(meter)?],
                "current-controlled branch current",
            )?,
            Device::CurrentSensor => {
                required = Some(0.);
                x[link
                    .current
                    .ok_or("P_CONTROL_MNA missing current-meter branch current")?]
            }
            Device::Fixed(v) => {
                required = Some(v);
                x[link
                    .current
                    .ok_or("P_CONTROL_MNA missing ideal branch current")?]
            }
            Device::Vcvs {
                sense: [a, b],
                gain,
            } => {
                required = Some(mul(gain, voltage_drop(a, b)?, "controlled branch voltage")?);
                x[link
                    .current
                    .ok_or("P_CONTROL_MNA missing controlled branch current")?]
            }
            Device::Ccvs { meter, gain } => {
                required = Some(mul(
                    gain,
                    x[meter_column(meter)?],
                    "current-controlled branch voltage",
                )?);
                x[link
                    .current
                    .ok_or("P_CONTROL_MNA missing current-controlled voltage branch current")?]
            }
        };
        if let Some(required) = required {
            let scale = voltage(p).abs().max(voltage(q).abs()).max(required.abs());
            if !close_enough(drop, required, scale, "controlled branch voltage residual")? {
                return Err(format!(
                    "P_CONTROL_MNA voltage constraint residual at {tag}"
                ));
            }
        }
        let open = matches!(link.device, Device::OpenSwitch);
        if !open {
            for (i, s) in oriented(link.out) {
                checked_sum(&mut balance[i].0, s * current, "controlled KCL sum")?;
                checked_sum(&mut balance[i].1, current.abs(), "controlled KCL scale")?;
            }
        }
        // Do not rewrite node potentials: only an ideal-short branch
        // reports zero voltage, after the same raw node-difference witness.
        let ideal_short = matches!(link.device, Device::CurrentSensor | Device::ClosedSwitch);
        let passive_ideal = open || ideal_short;
        let drop = if ideal_short { 0. } else { drop };
        let power = if passive_ideal {
            0.
        } else {
            mul(drop, current, "oriented controlled branch power")?
        };
        if !passive_ideal && !matches!(link.device, Device::Resistor(_)) {
            checked_sum(&mut delivered, -power, "signed source delivery")?;
        }
        checked_sum(&mut passive, power, "passive branch power sum")?;
        checked_sum(&mut power_scale, power.abs(), "passive branch power scale")?;
        readings.insert(
            tag,
            Reading {
                p,
                q,
                v: drop,
                i: current,
                power,
            },
        );
    }
    let mut max_kcl = 0_f64;
    for (&node, (sum, scale)) in names.iter().zip(balance) {
        if !close_enough(sum, 0., scale, "controlled KCL residual")? {
            return Err(format!("P_CONTROL_MNA KCL residual at {node}"));
        }
        max_kcl = max_kcl.max(sum.abs());
    }
    let scale = finite(
        power_scale + heat + delivered.abs(),
        "controlled power budget",
    )?;
    let difference = finite(delivered - heat, "controlled power ledger")?;
    if !close_enough(passive, 0., scale, "sum of physical branch power")?
        || !close_enough(difference, 0., scale, "controlled power balance")?
    {
        return Err("P_CONTROL_MNA signed branch power does not balance".into());
    }
    Ok(Point {
        voltages: nodes
            .into_iter()
            .map(|(name, i)| (name, voltage(i)))
            .collect(),
        readings,
        names,
        delivered,
        heat,
        max_kcl,
        max_power: passive.abs().max(difference.abs()),
    })
}

pub(super) fn run(model: &Physics) -> Result<PhysicsRun> {
    let (step, end) = model.timing.ok_or("P_TIME missing time")?;
    let times = grid(step, end)?;
    let per_sample = model.nodes.len()
        + 1
        + model.branches.len()
        + model.controls.len()
        + model.sensors.len()
        + model.switches.len();
    if times.len().saturating_mul(per_sample) > AUDIT_ROWS {
        return Err("P_LIMIT electrical audit row budget exceeded".into());
    }
    let point = solve(model)?;
    let observations = sensor::observe(
        &model.sensors,
        |node| point.voltages.get(node).copied(),
        |tag| point.readings.get(tag).map(|r| r.i),
    )?;
    let (variant, extra_json) = if has_current_control(model) {
        ("current_controlled_dc", sensor::json(&observations))
    } else if !model.switches.is_empty() {
        (
            "switched_dc",
            format!(
                "{}{}",
                sensor::json(&observations),
                switch::json(&model.switches)
            ),
        )
    } else if observations.is_empty() {
        ("controlled_dc", String::new())
    } else {
        ("instrumented_dc", sensor::json(&observations))
    };
    let mut traces = [
        ("P_source_delivered", "W"),
        ("P_resistor", "W"),
        ("P_balance", "W"),
        ("E_source_delivered", "J"),
        ("E_resistor", "J"),
        ("E_balance", "J"),
    ]
    .map(|(name, unit)| Trace {
        name: name.into(),
        unit: unit.into(),
        values: Vec::with_capacity(times.len()),
    });
    let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
    let mut max_energy = 0_f64;
    let (mut e_source, mut e_resistor) = (0., 0.);
    let power_balance = finite(point.delivered - point.heat, "controlled power difference")?;
    for &t in &times {
        e_source = mul(t, point.delivered, "controlled source energy")?;
        e_resistor = mul(t, point.heat, "controlled resistor energy")?;
        let defect = finite(e_source - e_resistor, "controlled energy balance")?;
        let scale = finite(e_source.abs() + e_resistor, "controlled energy budget")?;
        if !close_enough(defect, 0., scale, "controlled energy closure")? {
            return Err("P_ENERGY signed controlled ledger did not close".into());
        }
        max_energy = max_energy.max(defect.abs());
        for (trace, v) in traces.iter_mut().zip([
            point.delivered,
            point.heat,
            power_balance,
            e_source,
            e_resistor,
            defect,
        ]) {
            trace.values.push(v);
        }
        for (tag, v) in &point.voltages {
            let _ = writeln!(audit, "{t},node,{tag},,,{v},,");
        }
        for (tag, r) in &point.readings {
            let _ = writeln!(
                audit,
                "{t},branch,{tag},{},{},{},{},{}",
                point.names[r.p], point.names[r.q], r.v, r.i, r.power
            );
        }
        sensor::append_audit(&mut audit, t, &observations);
        if audit.len() > AUDIT_BYTES {
            return Err("P_LIMIT electrical audit byte budget exceeded".into());
        }
    }
    let controls = model.controls.iter().map(|(tag, c)| match &c.law {
        Law::Vcvs(sense) | Law::Vccs(sense) => Ok(format!(
            r#"{}:{{"kind":"{}","control_from":{},"control_to":{},"gain":{},"gain_unit":"{}"}}"#,
            quote(tag), c.law.label(), quote(&sense[0]), quote(&sense[1]), c.gain, c.law.unit()
        )),
        Law::Ccvs(meter) | Law::Cccs(meter) => {
            let sensor = model.sensors.get(meter)
                .filter(|probe| probe.is_current())
                .ok_or_else(|| format!("P_CONTROL_MNA missing physical current-meter metadata {meter}"))?;
            Ok(format!(
                r#"{}:{{"kind":"{}","control_sensor":{},"control_from":{},"control_to":{},"gain":{},"gain_unit":"{}"}}"#,
                quote(tag), c.law.label(), quote(meter), quote(&sensor.ends[0]), quote(&sensor.ends[1]), c.gain, c.law.unit()
            ))
        }
    }).collect::<Result<Vec<_>>>()?.join(",");
    let nodes = point
        .voltages
        .iter()
        .map(|(tag, v)| format!("{}:{v}", quote(tag)))
        .collect::<Vec<_>>()
        .join(",");
    let branches = point
        .readings
        .iter()
        .map(|(tag, r)| {
            format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{},"current_a":{},"power_w":{}}}"#,
                quote(tag),
                quote(point.names[r.p]),
                quote(point.names[r.q]),
                r.v,
                r.i,
                r.power
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        concat!(
            r#"{{"schema":1,"format":"ruat-physics 1","variant":"{}","status":"unchecked","samples":{},{}"#,
            r#""controls":{{{}}},"capacitor":null,"inductor":null,"initial_energy_j":0,"#,
            r#""source_delivered_power_w":{},"resistor_power_w":{},"#,
            r#""max_kcl_a":{},"max_abs_power_balance_w":{},"max_abs_energy_defect_j":{},"#,
            r#""final_source_energy_j":{},"final_resistor_energy_j":{},"final_voltages_v":{{{}}},"final_branches":{{{}}}}}"#
        ),
        variant,
        times.len(),
        extra_json,
        controls,
        point.delivered,
        point.heat,
        point.max_kcl,
        point.max_power,
        max_energy,
        e_source,
        e_resistor,
        nodes,
        branches
    );
    Ok(PhysicsRun {
        waves: Waveforms::new(times, traces.into())?,
        audit,
        json,
    })
}
