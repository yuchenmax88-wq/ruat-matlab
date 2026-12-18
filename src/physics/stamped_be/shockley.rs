//! Strict dual-rail implicit RC: one Shockley contribution in the shared terminal plan.
use crate::physics::SparseShockley;

use super::{
    AUDIT_BYTES, AUDIT_ROWS, Arithmetic, Column, Defects, Element, Frame, LinearResidual, Network,
    Node, Physics, PhysicsRun, Point, ROW_ABS, ROW_REL, Reading, Result, Row, StampPlan, Terminals,
    Trace, Unknown, Waveforms, abs_bound, add, diode, energy, finite, fixed_drop, grid, mul, quote,
    scatter, sparse_mna,
};
use std::collections::BTreeSet;

const MAX_STEPS: usize = 2048;
const MAX_SOLVES: usize = 8192;
const MAX_EVALUATIONS: usize = 65_536;
const TRIALS: usize = 32;
const MIN_RAIL_GAIN: f64 = 1. / 4096.;
const MAX_RAIL_GAIN: f64 = 1. / 8.;
const MIN_RAIL_DROP: f64 = 1. / 1024.;

const SPARSE_TOPOLOGY: &str = "P_STAMP_DIODE_TOPOLOGY residual-be-sparse requires the bounded RC–Shockley circuit without controls";
const RAIL_VCCS_TOPOLOGY: &str = "P_STAMP_DIODE_TOPOLOGY residual-be-sparse-rail-vccs requires the bounded RC–Shockley circuit with one fixed-rail-sensed VCCS";

pub(super) fn required_sparse_topology(model: &Physics) -> Option<&'static str> {
    model.sparse_shockley.map(|kind| match kind {
        SparseShockley::Passive => SPARSE_TOPOLOGY,
        SparseShockley::RailVccs => RAIL_VCCS_TOPOLOGY,
    })
}

pub(super) fn selected(model: &Physics) -> Option<(&str, &diode::Device)> {
    // Preserve the established old residual-mode rejection (including its
    // exact device ordering) of all previously authored controlled mixtures.
    if model.controls.is_empty() || model.sparse_shockley == Some(SparseShockley::RailVccs) {
        model
            .diode
            .as_ref()
            .map(|(tag, device)| (tag.as_str(), device))
    } else {
        None
    }
}

#[derive(Clone, Copy)]
pub(super) struct Junction {
    pub(super) terminals: [Unknown; 2],
    pub(super) law: diode::ShockleyLaw,
}

impl Junction {
    fn voltage(self, x: &[f64]) -> f64 {
        let [a, b] = self.terminals;
        x[a.0] - x[b.0]
    }

    fn admits(self, x: &[f64]) -> bool {
        let [lo, hi] = self.law.envelope();
        (lo..=hi).contains(&self.voltage(x))
    }

    fn contribute(
        self,
        tag: &str,
        x: &[f64],
        residuals: &mut [(f64, f64)],
        jacobian: &mut TerminalSystem,
    ) -> Result<()> {
        let (current, slope) = self.law.current_slope(tag, self.voltage(x))?;
        let [a, b] = self.terminals;
        let oriented = [(a, 1.), (b, -1.)];
        for (u, sign) in oriented {
            let row = u.row();
            scatter(&mut residuals[row.0], sign * current)?;
            for (v, polarity) in oriented {
                let col = v.column();
                jacobian.add(
                    row,
                    col,
                    sign * polarity * slope,
                    "residual BE analytic Shockley Jacobian coefficient",
                )?;
            }
        }
        Ok(())
    }
}

fn topology_error(tag: &str, detail: &str) -> String {
    format!("P_STAMP_DIODE_TOPOLOGY {tag}: {detail}")
}

fn range_error(tag: &str, detail: &str) -> String {
    format!("P_STAMP_DIODE_RANGE {tag}: {detail}")
}

struct Circuit {
    capacitance: f64,
    initial: f64,
    capacitor_sign: f64,
    rail_drop: f64,
    total_r: f64,
    rail_vccs: bool,
}

pub(super) fn validate(model: &Physics, ground: &str, tag: &str, d: &diode::Device) -> Result<()> {
    topology(model, ground, tag, d).map(|_| ())
}

fn topology(model: &Physics, ground: &str, tag: &str, device: &diode::Device) -> Result<Circuit> {
    let forbidden = model
        .sensors
        .keys()
        .map(String::as_str)
        .chain(model.switches.keys().map(String::as_str))
        .chain(model.bjt.iter().map(|(name, _)| name.as_str()))
        .chain(model.branches.iter().filter_map(|(name, b)| {
            matches!(b.device, Element::Sine(_) | Element::L { .. }).then_some(name.as_str())
        }))
        .min();
    if let Some(name) = forbidden {
        return Err(topology_error(
            name,
            "device is unsupported in residual BE Shockley RC",
        ));
    }
    let (_, end) = model.timing.ok_or("P_TIME missing time declaration")?;
    if end > 60. {
        return Err(range_error(tag, "time horizon exceeds 60 s"));
    }
    let terminals = Terminals::new(model, ground);
    let diode_ends = terminals.pair(tag, device.terminals())?;
    let [anode, cathode] = diode_ends.0;
    if diode_ends.0.contains(&terminals.ground) {
        return Err(topology_error(
            tag,
            "diode terminals must both be nonground",
        ));
    }
    let (mut voltage, mut resistor, mut capacitors) = (Vec::new(), Vec::new(), Vec::new());
    for (name, branch) in &model.branches {
        let ends = terminals.pair(name, [&branch.from, &branch.to])?;
        match branch.device {
            Element::R(r) => {
                if !(1.0..=1e6).contains(&r) {
                    return Err(range_error(
                        name,
                        "fixed resistors must be 1 through 1e6 ohm",
                    ));
                }
                resistor.push((ends, r));
            }
            Element::V(v) => {
                if v.abs() > 24. {
                    return Err(range_error(
                        name,
                        "fixed voltage source magnitude exceeds 24 V",
                    ));
                }
                voltage.push((name.as_str(), ends, v));
            }
            Element::C { value, initial } => {
                if !(1e-6..=1e3).contains(&value) {
                    return Err(range_error(name, "capacitance must be 1e-6 through 1e3 F"));
                }
                capacitors.push((name.as_str(), ends, value, initial));
            }
            _ => {
                return Err(topology_error(
                    name,
                    "device is unsupported in residual BE Shockley RC",
                ));
            }
        }
    }
    let mut fixed = Vec::new();
    for &(name, ends, v) in &voltage {
        if let Some(path) = fixed_drop(&fixed, ends)? {
            let error = v - path;
            let reason = if error == 0. {
                "compatible but non-unique"
            } else if abs_bound(error, v.abs() + path.abs())? {
                "ambiguous"
            } else {
                "inconsistent"
            };
            return Err(format!(
                "P_STAMP_RANK {name}: {reason} ideal voltage-source cycle"
            ));
        }
        fixed.push((ends, v));
    }
    if let [(name, ends, _, authored)] = capacitors.as_slice() {
        if ends.0 != [anode, cathode] && ends.0 != [cathode, anode] {
            return Err(topology_error(
                name,
                "capacitor must join the same two nonground nodes as the diode",
            ));
        }
        if let Some(locked) = fixed_drop(&fixed, *ends)? {
            let diff = *authored - locked;
            if diff == 0. {
                return Err(format!(
                    "P_STAMP_CONSTRAINT {name}: initial capacitor voltage is fixed by an ideal source path"
                ));
            }
            if abs_bound(diff, authored.abs() + locked.abs())? {
                return Err(format!(
                    "P_STAMP_RANK {name}: ambiguous capacitor initial constraint against fixed source path"
                ));
            }
            return Err(format!(
                "P_STAMP_INITIAL {name}: authored capacitor voltage conflicts with the fixed source path"
            ));
        }
    }
    // Reachability cannot use either the diode or the capacitor as a return.
    let mut seen = BTreeSet::from([terminals.ground]);
    loop {
        let before = seen.len();
        for &[a, b] in resistor
            .iter()
            .map(|(ends, _)| &ends.0)
            .chain(voltage.iter().map(|(_, ends, _)| &ends.0))
        {
            if seen.contains(&a) || seen.contains(&b) {
                seen.extend([a, b]);
            }
        }
        if seen.len() == before {
            break;
        }
    }
    let floating = terminals
        .ids
        .iter()
        .filter_map(|(&n, idx)| (!seen.contains(idx)).then_some(n))
        .collect::<Vec<_>>();
    if !floating.is_empty() {
        return Err(format!(
            "P_FLOATING no path to {ground}: {}",
            floating.join(", ")
        ));
    }
    let wrong_counts = || {
        topology_error(
            tag,
            "expected one capacitor, two resistors, two fixed voltage sources and four non-reference nodes",
        )
    };
    let [(_, c, capacitance, initial)] = capacitors.as_slice() else {
        return Err(wrong_counts());
    };
    if resistor.len() != 2 || voltage.len() != 2 || model.nodes.len() != 4 {
        return Err(wrong_counts());
    }
    let wrong_rails = || {
        topology_error(
            tag,
            "expected two distinct grounded bias rails, each feeding one diode terminal through one resistor",
        )
    };
    let rail = |node: Node| -> Option<(Node, f64, f64)> {
        let (other, resistance) = resistor.iter().find_map(|(ends, r)| {
            let [a, b] = ends.0;
            if a == node {
                Some((b, *r))
            } else if b == node {
                Some((a, *r))
            } else {
                None
            }
        })?;
        if diode_ends.0.contains(&other) || other == terminals.ground {
            return None;
        }
        voltage.iter().find_map(|(_, ends, v)| {
            let [a, b] = ends.0;
            if a == other && b == terminals.ground {
                Some((other, *v, resistance))
            } else if b == other && a == terminals.ground {
                Some((other, -*v, resistance))
            } else {
                None
            }
        })
    };
    let (pa, va, ra) = rail(anode).ok_or_else(wrong_rails)?;
    let (pb, vb, rb) = rail(cathode).ok_or_else(wrong_rails)?;
    if pa == pb {
        return Err(wrong_rails());
    }
    let capacitor_sign = if c.0 == diode_ends.0 { 1. } else { -1. };
    let rail_drop = va - vb;
    let rail_vccs = model.sparse_shockley == Some(SparseShockley::RailVccs);
    if rail_vccs {
        if model.controls.len() != 1 {
            return Err(RAIL_VCCS_TOPOLOGY.into());
        }
        let (name, source) = model.controls.first_key_value().ok_or(RAIL_VCCS_TOPOLOGY)?;
        let source = source
            .vccs_terminals()
            .ok_or_else(|| topology_error(name, "only one rail-sensed VCCS is supported"))?;
        if c.0 != diode_ends.0 || terminals.pair(name, source.output)?.0 != diode_ends.0 {
            return Err(topology_error(
                name,
                "VCCS output, capacitor and diode must have the same orientation",
            ));
        }
        if terminals.pair(name, source.sense)?.0 != [pa, pb] {
            return Err(topology_error(
                name,
                "VCCS sense must join the two disjoint fixed rails in diode-feed order",
            ));
        }
        if !(MIN_RAIL_GAIN..=MAX_RAIL_GAIN).contains(&source.gain) {
            return Err(range_error(name, "VCCS gain must be 2^-12 through 2^-3 S"));
        }
        if rail_drop.abs() < MIN_RAIL_DROP {
            return Err(range_error(
                name,
                "authored rail difference magnitude must be at least 2^-10 V",
            ));
        }
    }
    Ok(Circuit {
        capacitance: *capacitance,
        initial: *initial,
        capacitor_sign,
        rail_drop,
        total_r: ra + rb,
        rail_vccs,
    })
}

impl Circuit {
    fn screen(&self, frame: Frame, tag: &str, law: diode::ShockleyLaw) -> Result<()> {
        let [lo, hi] = law.envelope();
        if frame.ordinal == 0 {
            let forced = self.capacitor_sign * self.initial;
            if !(lo..=hi).contains(&forced) {
                return Err(format!(
                    "P_STAMP_DIODE_DOMAIN {tag} t0: authored capacitor voltage fixes a diode bias outside the supported Shockley envelope"
                ));
            }
            return Ok(());
        }
        // The old passive scalar screen lacks the signed VCCS work branch.
        // The new route uses the bounded terminal Newton solve and certified
        // raw states, not an early physical no-root assertion.
        if self.rail_vccs {
            return Ok(());
        }
        let prior = self.capacitor_sign * frame.previous[0];
        let step = frame.step_over(self.capacitance)?;
        // Signed endpoint exclusion only. The derivative of this scalar
        // relation is strictly positive on the envelope; no scalar root is
        // estimated or used by the vector Newton solve or physical output.
        let end = |v| -> Result<(f64, f64)> {
            let feed = mul(
                step,
                (v - self.rail_drop) / self.total_r,
                "Shockley domain feed term",
            )?;
            let diode = mul(step, law.current(tag, v)?, "Shockley domain diode term")?;
            let residual = finite(v - prior + feed + diode, "Shockley endpoint sign witness")?;
            let scale = v.abs() + prior.abs() + feed.abs() + diode.abs();
            Ok((residual, 2e-15 + 32. * f64::EPSILON * scale))
        };
        let (left, left_limit) = end(lo)?;
        let (right, right_limit) = end(hi)?;
        if left > left_limit || right < -right_limit {
            return Err(format!(
                "P_STAMP_DIODE_DOMAIN {tag} {}: no root in the supported inclusive Shockley envelope",
                frame.label()
            ));
        }
        Ok(())
    }
}

enum TerminalSystem {
    Dense(LinearResidual),
    Sparse(sparse_mna::DynamicMatrix),
}

impl TerminalSystem {
    fn add(&mut self, row: Row, column: Column, term: f64, label: &str) -> Result<()> {
        match self {
            Self::Dense(eq) => add(&mut eq.jacobian[row.0 * eq.n + column.0], term, label),
            Self::Sparse(eq) => eq.coefficient(row, column, term, label),
        }
    }

    fn rhs(&self) -> &[f64] {
        match self {
            Self::Dense(eq) => &eq.rhs,
            Self::Sparse(eq) => &eq.rhs,
        }
    }

    fn rhs_mut(&mut self) -> &mut [f64] {
        match self {
            Self::Dense(eq) => &mut eq.rhs,
            Self::Sparse(eq) => &mut eq.rhs,
        }
    }
}

struct Evaluation {
    linear: TerminalSystem,
    bounds: Vec<f64>,
    #[cfg(test)]
    signed_f: Vec<f64>,
}

impl StampPlan {
    fn shockley_system(&self, frame: Frame, sparse: bool) -> Result<TerminalSystem> {
        if !sparse {
            return self
                .assemble(frame, Arithmetic::Mixed, None)
                .map(TerminalSystem::Dense);
        }
        let mut eq = sparse_mna::DynamicMatrix::new(self.n);
        self.visit_coefficients(frame, None, |r, c, value| {
            eq.coefficient(r, c, value, Arithmetic::Mixed.jacobian_label())
        })?;
        for (r, v) in self.forcing_at(frame) {
            add(&mut eq.rhs[r.0], v, "residual BE forcing value")?;
        }
        Ok(TerminalSystem::Sparse(eq))
    }

    fn shockley_linearization(
        &self,
        frame: Frame,
        x: &[f64],
        tag: &str,
        sparse: bool,
    ) -> Result<Evaluation> {
        let mut linear = self.shockley_system(frame, sparse)?;
        let mut rows = self.affine_residual(frame, x)?;
        let junction = self
            .diode
            .ok_or_else(|| topology_error(tag, "missing compiled Shockley stamp"))?;
        junction.contribute(tag, x, &mut rows, &mut linear)?;
        let mut bounds = Vec::with_capacity(rows.len());
        #[cfg(test)]
        let mut signed_f = Vec::with_capacity(rows.len());
        for (rhs, (f, scale)) in linear.rhs_mut().iter_mut().zip(rows) {
            #[cfg(test)]
            signed_f.push(f);
            *rhs = -f;
            bounds.push(ROW_ABS + ROW_REL * scale);
        }
        Ok(Evaluation {
            linear,
            bounds,
            #[cfg(test)]
            signed_f,
        })
    }
}

impl Evaluation {
    fn merit(&self, scales: &[f64]) -> f64 {
        self.linear
            .rhs()
            .iter()
            .zip(scales)
            .map(|(f, scale)| f.abs() / scale)
            .fold(0., f64::max)
    }
}

#[derive(Default)]
struct Meter {
    solves: usize,
    evaluations: usize,
    updates: usize,
    max_updates: usize,
    backtracks: usize,
    sparse: Option<SparseBackend>,
}

struct SparseBackend {
    axes: (Vec<String>, Vec<String>),
    stats: sparse_mna::DynamicStats,
}

impl Meter {
    fn eval(&mut self, plan: &StampPlan, frame: Frame, x: &[f64], tag: &str) -> Result<Evaluation> {
        if self.evaluations >= MAX_EVALUATIONS {
            return Err("P_LIMIT residual BE Shockley evaluation budget exceeded".into());
        }
        self.evaluations += 1;
        plan.shockley_linearization(frame, x, tag, self.sparse.is_some())
    }

    fn solve(
        &mut self,
        eq: TerminalSystem,
        tag: &str,
        frame: Frame,
        before_scaling: impl FnOnce(&LinearResidual),
        after_sparse: impl FnOnce(&sparse_mna::Original, &[f64]),
    ) -> Result<Vec<f64>> {
        if self.solves >= MAX_SOLVES {
            return Err("P_LIMIT residual BE Shockley linear solve budget exceeded".into());
        }
        self.solves += 1;
        match eq {
            TerminalSystem::Dense(eq) => {
                if self.sparse.is_some() {
                    return Err("P_STAMP_DIODE_SPARSE refusing dense fallback".into());
                }
                before_scaling(&eq);
                eq.solve_scaled(Arithmetic::Mixed, || format!(
                    "P_STAMP_DIODE_RANK {tag} {}: terminal Newton Jacobian is singular or ill-conditioned",
                    frame.label()
                ))
            }
            TerminalSystem::Sparse(eq) => {
                let backend = self
                    .sparse
                    .as_mut()
                    .ok_or("P_STAMP_DIODE_SPARSE missing explicit backend")?;
                let operator = eq.into_original()?;
                let solution = backend
                    .stats
                    .solve(&operator, &backend.axes)
                    .map_err(|reason| {
                        format!("P_STAMP_DIODE_SPARSE {tag} {}: {reason}", frame.label())
                    })?;
                after_sparse(&operator, &solution);
                Ok(solution)
            }
        }
    }
}

fn landed_error(tag: &str, frame: Frame, message: &str) -> String {
    format!("P_STAMP_DIODE_RESIDUAL {tag} {}: {message}", frame.label())
}

fn solve(
    network: &Network<'_>,
    geometry: &Circuit,
    device: &diode::Device,
    tag: &str,
    frame: Frame,
    last: Option<&Point>,
    meter: &mut Meter,
) -> Result<Point> {
    let plan = &network.plan;
    geometry.screen(frame, tag, device.law())?;
    let junction = plan
        .diode
        .ok_or_else(|| topology_error(tag, "missing compiled Shockley stamp"))?;
    let mut x = if let Some(previous) = last {
        previous.x.clone()
    } else {
        // One actual shared affine initialization with the authored C hold.
        // This supplies a starting coordinate, never the published solution.
        meter.solve(
            plan.shockley_system(frame, meter.sparse.is_some())?,
            tag,
            frame,
            |_| {},
            |operator, returned| {
                #[cfg(test)]
                capture::record_sparse(network, frame, None, &[], &[], operator, returned);
                #[cfg(not(test))]
                let _ = (operator, returned);
            },
        )?
    };
    if !junction.admits(&x) {
        return Err(landed_error(
            tag,
            frame,
            "initial Newton coordinates outside the supported raw diode interval",
        ));
    }
    let mut evaluation = meter.eval(plan, frame, &x, tag)?;
    let mut updates = 0;
    while evaluation.merit(&evaluation.bounds) > 1. {
        if updates == device.budget() {
            return Err(format!(
                "P_STAMP_DIODE_CONVERGENCE {tag} {}: exhausted {updates} Newton updates",
                frame.label()
            ));
        }
        let baseline = evaluation.merit(&evaluation.bounds);
        let Evaluation {
            linear,
            bounds,
            #[cfg(test)]
            signed_f,
        } = evaluation;
        let delta = meter.solve(
            linear,
            tag,
            frame,
            |used| {
                #[cfg(test)]
                capture::record(network, frame, updates, &x, &signed_f, used);
                #[cfg(not(test))]
                let _ = used;
            },
            |operator, returned| {
                #[cfg(test)]
                capture::record_sparse(
                    network,
                    frame,
                    Some(updates),
                    &x,
                    &signed_f,
                    operator,
                    returned,
                );
                #[cfg(not(test))]
                let _ = (operator, returned);
            },
        )?;
        let mut alpha = 1.;
        let mut trial = None;
        for _ in 0..TRIALS {
            let candidate = x
                .iter()
                .zip(&delta)
                .map(|(x, d)| x + alpha * d)
                .collect::<Vec<_>>();
            if candidate.iter().all(|v| v.is_finite()) && junction.admits(&candidate) {
                let tested = meter.eval(plan, frame, &candidate, tag)?;
                if tested.merit(&bounds) < baseline {
                    trial = Some((candidate, tested));
                    break;
                }
            }
            meter.backtracks += 1;
            alpha *= 0.5;
        }
        (x, evaluation) = trial.ok_or_else(|| format!(
            "P_STAMP_DIODE_CONVERGENCE {tag} {}: no admissible progressing Newton trial within {TRIALS} proposals",
            frame.label()
        ))?;
        #[cfg(test)]
        if meter.sparse.is_some() {
            capture::sparse_accepted(geometry.rail_vccs, frame, updates, alpha, &x);
        }
        updates += 1;
        meter.updates += 1;
    }
    meter.max_updates = meter.max_updates.max(updates);
    // Re-evaluate the exact landed values, never the trial delta or a local
    // reduced-port solution. Original independent branch/KCL/BE follows below.
    let landed = meter.eval(plan, frame, &x, tag)?;
    if landed.merit(&landed.bounds) > 1. {
        return Err(landed_error(
            tag,
            frame,
            "landed state failed original terminal residual certification",
        ));
    }
    if frame.ordinal == 0 && geometry.initial != 0. {
        let c =
            network.storage[0].ok_or_else(|| topology_error(tag, "missing compiled capacitor"))?;
        let actual = network.terminals.raw_drop(&x, network.components[c].ends)?;
        let authored = geometry.initial;
        if actual == 0.
            || actual.signum() != authored.signum()
            || (actual - authored).abs() > 0.5 * authored.abs()
        {
            return Err(landed_error(
                tag,
                frame,
                "authored nonzero capacitor voltage cannot be certified at the raw terminals",
            ));
        }
    }
    network
        .audit(x, frame)
        .map_err(|why| landed_error(tag, frame, &why))
}

#[derive(Default)]
struct Ledger {
    initial: f64,
    source: f64,
    controlled: f64,
    heat: f64,
    diode: f64,
    stored: f64,
    numeric: f64,
    balance: f64,
    maximum: f64,
}

impl Ledger {
    fn record(
        &mut self,
        frame: Frame,
        point: &Point,
        c: f64,
        tag: &str,
        rail_vccs: bool,
    ) -> Result<()> {
        self.stored = energy(c, point.state[0])?;
        if frame.ordinal == 0 {
            self.initial = self.stored;
        } else {
            for (sum, power) in [
                (&mut self.source, point.p_fixed),
                (&mut self.heat, point.p_heat),
                (&mut self.diode, point.p_diode),
            ] {
                add(
                    sum,
                    mul(frame.h, power, "Shockley BE signed endpoint work")?,
                    "Shockley BE accumulated branch work",
                )?;
            }
            if rail_vccs {
                add(
                    &mut self.controlled,
                    mul(frame.h, point.p_controlled, "Shockley BE signed VCCS work")?,
                    "Shockley BE accumulated VCCS work",
                )?;
            }
            add(
                &mut self.numeric,
                energy(c, point.delta[0])?,
                "Shockley BE numerical dissipation",
            )?;
        }
        let mut available = self.initial + self.source;
        let mut supplied_scale = self.initial + self.source.abs();
        if rail_vccs {
            available += self.controlled;
            supplied_scale += self.controlled.abs();
        }
        self.balance = finite(
            available - self.heat - self.diode - self.stored - self.numeric,
            "Shockley BE energy balance",
        )?;
        let scale = finite(
            supplied_scale + self.heat + self.diode + self.stored + self.numeric,
            "Shockley BE energy scale",
        )?;
        if self.balance.abs() > 2e-12 + 1e-10 * scale {
            return Err(landed_error(
                tag,
                frame,
                "signed work and numerical dissipation do not balance",
            ));
        }
        self.maximum = self.maximum.max(self.balance.abs());
        Ok(())
    }
}

const TRACES: [(&str, &str); 11] = [
    ("step", "s"),
    ("Vc", "V"),
    ("Ic", "A"),
    ("Vd", "V"),
    ("Id", "A"),
    ("E_source_delivered", "J"),
    ("E_resistor", "J"),
    ("E_diode", "J"),
    ("E_capacitor", "J"),
    ("E_BE_numerical_dissipation", "J"),
    ("E_balance", "J"),
];

pub(super) fn run(model: &Physics, tag: &str, device: &diode::Device) -> Result<PhysicsRun> {
    let ground = model
        .ground
        .as_deref()
        .ok_or("P_GROUND missing electrical reference")?;
    let geometry = topology(model, ground, tag, device)?;
    let (nominal, end) = model.timing.ok_or("P_TIME missing time declaration")?;
    let times = grid(nominal, end)?;
    let steps = times.len() - 1;
    if steps > MAX_STEPS {
        return Err("P_LIMIT residual BE Shockley interval budget exceeded".into());
    }
    let network = Network::compile_with_junction(model, Arithmetic::Mixed, Some((tag, device)))?;
    if times
        .len()
        .saturating_mul(network.terminals.names.len() + network.components.len())
        > AUDIT_ROWS
    {
        return Err("P_LIMIT electrical audit row budget exceeded".into());
    }
    let diode_index = network
        .components
        .iter()
        .position(|c| matches!(c.law, super::DeviceLaw::Shockley(_)))
        .ok_or_else(|| topology_error(tag, "missing compiled Shockley branch"))?;
    let mut intervals = Vec::with_capacity(times.len());
    intervals.push(0.);
    for (k, pair) in times.windows(2).enumerate() {
        let h = finite(pair[1] - pair[0], "residual BE actual time spacing")?;
        if h <= 16. * f64::EPSILON * pair[0].abs().max(pair[1].abs()) {
            return Err(format!(
                "P_STAMP_STEP {}: interval is too small to certify on the binary64 time grid",
                k + 1
            ));
        }
        Frame {
            ordinal: k + 1,
            h,
            previous: [0.; 2],
        }
        .step_over(geometry.capacitance)?;
        intervals.push(h);
    }
    let mut wave = TRACES.map(|(name, unit)| Trace {
        name: name.into(),
        unit: unit.into(),
        values: Vec::with_capacity(times.len()),
    });
    let mut controlled_wave = geometry.rail_vccs.then(|| Trace {
        name: "E_controlled_delivered".into(),
        unit: "J".into(),
        values: Vec::with_capacity(times.len()),
    });
    let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
    let mut ledger = Ledger::default();
    let mut meter = Meter {
        sparse: model.sparse_shockley.map(|_| SparseBackend {
            axes: sparse_mna::coordinates(&network),
            stats: sparse_mna::DynamicStats::default(),
        }),
        ..Meter::default()
    };
    let mut defects = Defects::default();
    let mut initial_rate = 0.;
    let mut last: Option<Point> = None;
    for (ordinal, (&t, &h)) in times.iter().zip(&intervals).enumerate() {
        let previous = last.as_ref().map_or([geometry.initial, 0.], |p| p.state);
        let frame = Frame {
            ordinal,
            h,
            previous,
        };
        let point = solve(
            &network,
            &geometry,
            device,
            tag,
            frame,
            last.as_ref(),
            &mut meter,
        )?;
        if ordinal == 0 {
            initial_rate = point.rates[0];
        }
        defects.include(&point.defects);
        ledger.record(frame, &point, geometry.capacitance, tag, geometry.rail_vccs)?;
        let Reading {
            voltage: vd,
            current: id,
            ..
        } = point.branches[diode_index];
        for (trace, value) in wave.iter_mut().zip([
            h,
            point.storage[0].voltage,
            point.storage[0].current,
            vd,
            id,
            ledger.source,
            ledger.heat,
            ledger.diode,
            ledger.stored,
            ledger.numeric,
            ledger.balance,
        ]) {
            trace.values.push(value);
        }
        if let Some(trace) = &mut controlled_wave {
            trace.values.push(ledger.controlled);
        }
        network.append_audit(&mut audit, t, &point)?;
        #[cfg(test)]
        if meter.sparse.is_some() {
            capture::sparse_sample(geometry.rail_vccs, frame, t, &point, &ledger);
        }
        if audit.len() > AUDIT_BYTES {
            return Err("P_LIMIT electrical audit byte budget exceeded".into());
        }
        last = Some(point);
    }
    let point = last.ok_or("P_STAMP_DIODE_RESIDUAL missing physical endpoint")?;
    let summary = Summary {
        nominal,
        steps,
        last_step: intervals[steps],
        initial_rate,
        ledger,
        defects,
        meter,
    };
    let json = report(&network, tag, device, &geometry, &point, &summary)?;
    Ok(PhysicsRun {
        waves: Waveforms::new(times, wave.into_iter().chain(controlled_wave).collect())?,
        audit,
        json,
    })
}

struct Summary {
    nominal: f64,
    steps: usize,
    last_step: f64,
    initial_rate: f64,
    ledger: Ledger,
    defects: Defects,
    meter: Meter,
}

fn report(
    n: &Network<'_>,
    tag: &str,
    device: &diode::Device,
    circuit: &Circuit,
    p: &Point,
    s: &Summary,
) -> Result<String> {
    let nodes = n
        .terminals
        .ids
        .iter()
        .map(|(&name, &idx)| format!("{}:{:.24e}", quote(name), n.terminals.value(&p.x, idx)))
        .collect::<Vec<_>>()
        .join(",");
    let branches = n
        .components
        .iter()
        .zip(&p.branches)
        .map(|(c, r)| {
            let [a, b] = c.ends.0.map(|idx| n.terminals.label(idx));
            format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{:.24e},"current_a":{:.24e},"power_w":{:.24e}}}"#,
                quote(c.label),
                quote(a),
                quote(b),
                r.voltage,
                r.current,
                r.power
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let c = n.storage[0].ok_or_else(|| topology_error(tag, "missing compiled capacitor"))?;
    let cap = n.components[c];
    let [ca, cb] = cap.ends.0.map(|idx| n.terminals.label(idx));
    let [anode, cathode] = device.terminals();
    let model = device.law();
    let l = &s.ledger;
    let d = &s.defects;
    let m = &s.meter;
    let (variant, kind, sparse_fields) = if let Some(backend) = &m.sparse {
        let p = &backend.stats;
        (
            if circuit.rail_vccs {
                "mixed_shockley_sparse_rail_vccs_residual_be"
            } else {
                "mixed_shockley_sparse_residual_be"
            },
            "terminal_residual_be_shockley_sparse_pivoted_newton",
            format!(
                concat!(
                    r#","sparse_solves":{},"max_unscaled_nnz":{},"total_fill_insertions":{},"#,
                    r#""max_peak_live_nnz":{},"total_nonzero_pivots":{},"total_elimination_work":{}"#
                ),
                p.solves, p.original_nnz_max, p.fill_sum, p.live_nnz_max, p.pivot_sum, p.work_sum,
            ),
        )
    } else {
        (
            "mixed_shockley_residual_be",
            "terminal_residual_be_shockley_newton",
            String::new(),
        )
    };
    let controlled_field = if circuit.rail_vccs {
        format!(r#","final_controlled_energy_j":{}"#, l.controlled)
    } else {
        String::new()
    };
    Ok(format!(
        concat!(
            r#"{{"schema":1,"format":"ruat-physics 1","variant":"{variant}","status":"unchecked","samples":{},"#,
            r#""solver":{{"kind":"{kind}","dae_index":1,"unknowns":{},"steps":{},"nominal_step_s":{},"last_step_s":{},"#,
            r#""iteration_limit":{},"newton_iterations":{},"max_newton_iterations":{},"line_search_backtracks":{},"nonlinear_evaluations":{},"linear_solves":{}{sparse_fields},"#,
            r#""max_original_kcl_a":{},"max_source_constraint_v":{},"max_initial_c_defect_v":{},"max_be_c_defect_v":{},"max_original_power_defect_w":{}}},"#,
            r#""capacitor":{{"branch":{},"from":{},"to":{},"capacitance_f":{},"initial_voltage_v":{},"initial_dVc_dt_v_per_s":{}}},"inductor":null,"#,
            r#""diodes":{{{}:{{"kind":"shockley","from":{},"to":{},"saturation_current_a":{},"voltage_scale_v":{}}}}},"#,
            r#""initial_energy_j":{},"final_source_energy_j":{}{controlled_field},"final_resistor_energy_j":{},"final_diode_energy_j":{},"final_capacitor_energy_j":{},"#,
            r#""final_be_numerical_dissipation_j":{},"max_abs_energy_defect_j":{},"final_voltages_v":{{{}}},"final_branches":{{{}}}}}"#
        ),
        s.steps + 1,
        n.plan.n,
        s.steps,
        s.nominal,
        s.last_step,
        device.budget(),
        m.updates,
        m.max_updates,
        m.backtracks,
        m.evaluations,
        m.solves,
        d.kcl,
        d.source,
        d.initial[0],
        d.be[0],
        d.power,
        quote(cap.label),
        quote(ca),
        quote(cb),
        circuit.capacitance,
        circuit.initial,
        s.initial_rate,
        quote(tag),
        quote(anode),
        quote(cathode),
        model.saturation,
        model.scale,
        l.initial,
        l.source,
        l.heat,
        l.diode,
        l.stored,
        l.numeric,
        l.maximum,
        nodes,
        branches,
        variant = variant,
        kind = kind,
        sparse_fields = sparse_fields,
        controlled_field = controlled_field,
    ))
}

#[cfg(test)]
mod capture {
    use super::{Frame, Ledger, LinearResidual, Network, Physics, Point, quote, sparse_mna};
    use crate::physics::stamped_be::DeviceLaw;
    use std::cell::Cell;

    const PRIMARY: &str = "ruat-physics 1
analysis residual-be
time .125 s .34375 s
ground GND
node P
node B
node N
node A
voltage Upper P GND 2 V
voltage Lower N GND 1 V
resistor RA P A 1 ohm
resistor RB B N 3 ohm
capacitor Cap A B .03125 F 0 V
diode D A B 2.5e-10 A .025 V
";

    thread_local! {
        static ACTIVE: Cell<bool> = const { Cell::new(false) };
        static RECORDS: Cell<usize> = const { Cell::new(0) };
        static SPARSE_ACTIVE: Cell<Option<bool>> = const { Cell::new(None) };
        static SPARSE_RECORDS: Cell<usize> = const { Cell::new(0) };
        static SPARSE_STEPS: Cell<usize> = const { Cell::new(0) };
    }

    fn sparse_marker(rail_vccs: bool) -> Option<&'static str> {
        let subscribed = SPARSE_ACTIVE.get()?;
        assert_eq!(subscribed, rail_vccs);
        Some(if rail_vccs {
            "SHOCKLEY_SPARSE_RAIL_VCCS_BE"
        } else {
            "SHOCKLEY_SPARSE_BE"
        })
    }

    fn bit_array(values: &[f64]) -> String {
        let joined = values
            .iter()
            .map(|v| format!(r#""{:016x}""#, v.to_bits()))
            .collect::<Vec<_>>()
            .join(",");
        format!("[{joined}]")
    }

    fn labels(values: &[String]) -> String {
        let joined = values
            .iter()
            .map(|v| quote(v))
            .collect::<Vec<_>>()
            .join(",");
        format!("[{joined}]")
    }

    pub(super) fn record(
        n: &Network<'_>,
        frame: Frame,
        iteration: usize,
        x: &[f64],
        f: &[f64],
        solved: &LinearResidual,
    ) {
        if !ACTIVE.get() {
            return;
        }
        let dim = solved.n;
        assert_eq!(x.len(), dim);
        assert_eq!(f.len(), dim);
        assert_eq!(solved.rhs.len(), dim);
        assert_eq!(solved.jacobian.len(), dim * dim);
        assert!(
            f.iter()
                .zip(&solved.rhs)
                .all(|(&value, rhs)| (-value).to_bits() == rhs.to_bits())
        );
        let mut rows = vec![String::new(); dim];
        let mut columns = vec![String::new(); dim];
        for (&label, &node) in &n.terminals.ids {
            if let Some(k) = n.terminals.potential(node) {
                rows[k.0] = format!("kcl:{label}");
                columns[k.0] = format!("voltage:{label}");
            }
        }
        for c in &n.components {
            if let Some(k) = c.current {
                rows[k.0] = format!("branch:{}", c.label);
                columns[k.0] = format!("current:{}", c.label);
            }
        }
        assert!(rows.iter().chain(&columns).all(|x| !x.is_empty()));
        println!(
            concat!(
                r#"SHOCKLEY_BE_NEWTON {{"schema":1,"case":"primary_dual_rail","sample":{},"iteration":{},"#,
                r#""h_bits":"{:016x}","previous_vc_bits":"{:016x}","row_labels":{},"column_labels":{},"#,
                r#""x_bits":{},"f_bits":{},"j_bits":{},"rhs_bits":{}}}"#
            ),
            frame.ordinal,
            iteration,
            frame.h.to_bits(),
            frame.previous[0].to_bits(),
            labels(&rows),
            labels(&columns),
            bit_array(x),
            bit_array(f),
            bit_array(&solved.jacobian),
            bit_array(&solved.rhs),
        );
        RECORDS.set(RECORDS.get() + 1);
    }

    pub(super) fn record_sparse(
        n: &Network<'_>,
        frame: Frame,
        iteration: Option<usize>,
        x: &[f64],
        f: &[f64],
        input: &sparse_mna::Original,
        answer: &[f64],
    ) {
        let rail_vccs = n
            .components
            .iter()
            .any(|c| matches!(c.law, DeviceLaw::Vccs { .. }));
        let Some(marker) = sparse_marker(rail_vccs) else {
            return;
        };
        let (offsets, indices, values, rhs) = input.observed();
        let (rows, cols) = sparse_mna::coordinates(n);
        let width = n.plan.n;
        assert_eq!(offsets.len(), width + 1);
        assert_eq!(indices.len(), values.len());
        assert_eq!(rhs.len(), width);
        assert_eq!(answer.len(), width);
        let iteration_json = if let Some(i) = iteration {
            assert_eq!(x.len(), width);
            assert_eq!(f.len(), width);
            assert!(
                f.iter()
                    .zip(rhs)
                    .all(|(&v, r)| (-v).to_bits() == r.to_bits())
            );
            i.to_string()
        } else {
            assert_eq!(frame.ordinal, 0);
            assert!(x.is_empty() && f.is_empty());
            "null".into()
        };
        println!(
            concat!(
                r#"{marker} {{"schema":1,"stage":"consumed_solve","sample":{},"iteration":{},"h_bits":"{:016x}","previous_vc_bits":"{:016x}","#,
                r#""row_labels":{},"column_labels":{},"offsets":{:?},"indices":{:?},"j_bits":{},"rhs_bits":{},"x_bits":{},"f_bits":{},"returned_bits":{}}}"#
            ),
            frame.ordinal,
            iteration_json,
            frame.h.to_bits(),
            frame.previous[0].to_bits(),
            labels(&rows),
            labels(&cols),
            offsets,
            indices,
            bit_array(values),
            bit_array(rhs),
            bit_array(x),
            bit_array(f),
            bit_array(answer),
            marker = marker,
        );
        SPARSE_RECORDS.set(SPARSE_RECORDS.get() + 1);
    }

    pub(super) fn sparse_accepted(
        rail_vccs: bool,
        frame: Frame,
        iteration: usize,
        alpha: f64,
        x: &[f64],
    ) {
        if let Some(marker) = sparse_marker(rail_vccs) {
            println!(
                r#"{marker} {{"schema":1,"stage":"newton_accepted","sample":{},"iteration":{},"alpha_bits":"{:016x}","x_bits":{}}}"#,
                frame.ordinal,
                iteration,
                alpha.to_bits(),
                bit_array(x)
            );
        }
    }

    pub(super) fn sparse_sample(
        rail_vccs: bool,
        frame: Frame,
        t: f64,
        point: &Point,
        ledger: &Ledger,
    ) {
        if let Some(marker) = sparse_marker(rail_vccs) {
            let energies = [
                ledger.source,
                ledger.heat,
                ledger.diode,
                ledger.stored,
                ledger.numeric,
                ledger.balance,
                ledger.controlled,
            ];
            println!(
                concat!(
                    r#"{marker} {{"schema":1,"stage":"sample_committed","sample":{},"t_bits":"{:016x}","h_bits":"{:016x}","#,
                    r#""previous_vc_bits":"{:016x}","vc_bits":"{:016x}","x_bits":{},"energy_bits":{}}}"#
                ),
                frame.ordinal,
                t.to_bits(),
                frame.h.to_bits(),
                frame.previous[0].to_bits(),
                point.state[0].to_bits(),
                bit_array(&point.x),
                bit_array(&energies[..if rail_vccs { 7 } else { 6 }]),
                marker = marker,
            );
            SPARSE_STEPS.set(SPARSE_STEPS.get() + 1);
        }
    }

    #[test]
    fn sparse_newton_consumed_csr() {
        println!();
        SPARSE_ACTIVE.set(Some(false));
        SPARSE_RECORDS.set(0);
        SPARSE_STEPS.set(0);
        let deck = PRIMARY.replace(
            "analysis residual-be
",
            "analysis residual-be-sparse
",
        );
        let result = Physics::parse(&deck).and_then(|p| p.simulate());
        SPARSE_ACTIVE.set(None);
        let run = result.unwrap();
        assert_eq!(run.waves.time(), &[0., 0.125, 0.25, 0.34375]);
        assert_eq!(SPARSE_STEPS.get(), 4);
        assert!(SPARSE_RECORDS.get() >= 4); // at least seed and one correction per positive-time step
        assert!(
            run.json()
                .contains(&format!(r#""sparse_solves":{}"#, SPARSE_RECORDS.get()))
        );
    }

    #[test]
    fn sparse_rail_vccs_newton_consumed_csr() {
        println!();
        SPARSE_ACTIVE.set(Some(true));
        SPARSE_RECORDS.set(0);
        SPARSE_STEPS.set(0);
        let deck = PRIMARY.replace(
            "analysis residual-be",
            "analysis residual-be-sparse-rail-vccs",
        ) + "voltage-controlled-current Pump A B P N .03125 S\n";
        let result = Physics::parse(&deck).and_then(|p| p.simulate());
        SPARSE_ACTIVE.set(None);
        let run = result.unwrap();
        assert_eq!(run.waves.time(), &[0., 0.125, 0.25, 0.34375]);
        assert_eq!(SPARSE_STEPS.get(), 4);
        assert!(SPARSE_RECORDS.get() >= 4);
        assert!(
            run.json()
                .contains(&format!(r#""sparse_solves":{}"#, SPARSE_RECORDS.get()))
        );
    }

    #[test]
    fn newton_ab() {
        println!();
        ACTIVE.set(true);
        RECORDS.set(0);
        let result = Physics::parse(PRIMARY).and_then(|model| model.simulate());
        ACTIVE.set(false);
        let run = result.unwrap();
        assert_eq!(run.waves.time(), &[0., 0.125, 0.25, 0.34375]);
        assert!(RECORDS.get() >= 2);
    }
}
