//! Additive bounded R/V/C/L/VCCS closure on one compiled terminal residual.
//!
//! Devices author local affine equations. The plan owns typed global indices
//! and resolves them once; the dense solve consumes this plan without knowing
//! about any device, previous state, or output format.
use super::diode;
use super::{
    AUDIT_BYTES, AUDIT_ROWS, Element, Physics, PhysicsRun, Result, SOURCE_LIMIT, Trace, Waveforms,
    finite, grid, mul, quote,
};
use crate::Matrix;
mod shockley;
pub(super) mod sparse_mna;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

const MAX_STEPS: usize = 8192;
const MAX_WORK: usize = 100_000_000;
const ROW_ABS: f64 = 2e-13;
const ROW_REL: f64 = 128. * f64::EPSILON;
const FORBIDDEN: &str = "residual BE admits only fixed resistors, independent DC voltages, capacitor/inductor branches and VCCS";

fn add(to: &mut f64, part: f64, label: &str) -> Result<()> {
    *to = finite(*to + part, label)?;
    Ok(())
}

pub(super) fn strict_ratio(x: f64, y: f64, what: &str) -> Result<f64> {
    let z = finite(x / y, what)?;
    if z == 0. && x != 0. {
        return Err(format!("P_NUMERIC {what} underflows"));
    }
    Ok(z)
}

#[derive(Clone, Copy)]
enum Arithmetic {
    Mixed,
    Legacy,
}

impl Arithmetic {
    fn jacobian_label(self) -> &'static str {
        match self {
            Self::Mixed => "residual BE Jacobian coefficient",
            Self::Legacy => "DAE MNA coefficient",
        }
    }

    fn normalized(self, value: f64, largest: f64, rhs: bool) -> Result<f64> {
        match (self, rhs) {
            (Self::Mixed, false) => finite(value / largest, "residual BE row scale"),
            (Self::Mixed, true) => finite(value / largest, "residual BE forcing scale"),
            (Self::Legacy, false) => strict_ratio(value, largest, "DAE row scaling"),
            (Self::Legacy, true) => strict_ratio(value, largest, "DAE right-side scaling"),
        }
    }

    fn step_coefficient(self, ordinal: usize, h: f64, value: f64) -> Result<f64> {
        let q = h / value;
        if ordinal == 0 || q == 0. || !q.is_finite() {
            let code = match self {
                Self::Mixed => "P_STAMP_STEP",
                Self::Legacy => "P_DAE_STEP",
            };
            return Err(format!(
                "{code} {ordinal}: non-finite or underflowed storage coefficient"
            ));
        }
        Ok(q)
    }

    fn unsupported(self, label: &str) -> String {
        match self {
            Self::Mixed => format!("P_STAMP_TOPOLOGY {label}: {FORBIDDEN}"),
            Self::Legacy => format!(
                "P_DAE_TOPOLOGY {label}: backward Euler admits only fixed resistors, independent DC sources and capacitor/inductor branches"
            ),
        }
    }
}

fn abs_bound(defect: f64, scale: f64) -> Result<bool> {
    Ok(finite(defect, "residual BE physical defect")?.abs()
        <= ROW_ABS + ROW_REL * finite(scale, "residual BE physical defect scale")?)
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Node(usize);

#[derive(Clone, Copy)]
struct Row(usize);

#[derive(Clone, Copy)]
struct Column(usize);

#[derive(Clone, Copy)]
struct Unknown(usize);

impl Unknown {
    fn row(self) -> Row {
        Row(self.0)
    }

    fn column(self) -> Column {
        Column(self.0)
    }
}

#[derive(Clone, Copy)]
struct TerminalPair([Node; 2]);

impl TerminalPair {
    fn oriented(self) -> [(Node, f64); 2] {
        [(self.0[0], 1.), (self.0[1], -1.)]
    }
}

struct Terminals<'a> {
    names: Vec<&'a str>,
    ids: BTreeMap<&'a str, Node>,
    ground: Node,
}

impl<'a> Terminals<'a> {
    fn new(model: &'a Physics, ground: &'a str) -> Self {
        Self::from_nodes(&model.nodes, ground)
    }

    fn from_nodes(nodes: &'a BTreeSet<String>, ground: &'a str) -> Self {
        let mut names = nodes.iter().map(String::as_str).collect::<Vec<_>>();
        let g = Node(names.len());
        names.push(ground);
        let ids = names
            .iter()
            .enumerate()
            .map(|(i, &n)| (n, Node(i)))
            .collect();
        Self {
            names,
            ids,
            ground: g,
        }
    }

    fn pair(&self, label: &str, names: [&str; 2]) -> Result<TerminalPair> {
        let resolve = |n: &str| {
            self.ids
                .get(n)
                .copied()
                .ok_or_else(|| format!("P_PORT {label}: unknown electrical terminal {n}"))
        };
        Ok(TerminalPair([resolve(names[0])?, resolve(names[1])?]))
    }

    fn potential(&self, n: Node) -> Option<Unknown> {
        (n != self.ground).then_some(Unknown(n.0))
    }

    fn value(&self, x: &[f64], n: Node) -> f64 {
        self.potential(n).map_or(0., |k| x[k.0])
    }

    fn raw_drop(&self, x: &[f64], pair: TerminalPair) -> Result<f64> {
        let [a, b] = pair.0;
        finite(
            self.value(x, a) - self.value(x, b),
            "residual BE oriented voltage",
        )
    }

    fn label(&self, n: Node) -> &'a str {
        self.names[n.0]
    }
}

#[derive(Clone, Copy)]
enum Store {
    Capacitor,
    Inductor,
}

impl Store {
    fn index(self) -> usize {
        match self {
            Self::Capacitor => 0,
            Self::Inductor => 1,
        }
    }
}

#[derive(Clone, Copy)]
enum DeviceLaw {
    Resistor(f64),
    FixedVoltage(f64),
    Capacitor {
        value: f64,
        initial: f64,
    },
    Inductor {
        value: f64,
        initial: f64,
    },
    Vccs {
        sense: TerminalPair,
        gain: f64,
    },
    Shockley(diode::ShockleyLaw),
    CurrentMeter,
    Ccvs {
        meter: Unknown,
        transresistance: f64,
    },
}

#[derive(Clone, Copy)]
struct Component<'a> {
    label: &'a str,
    ends: TerminalPair,
    law: DeviceLaw,
    current: Option<Unknown>,
}

impl<'a> Component<'a> {
    fn auxiliary(self) -> Result<Unknown> {
        self.current.ok_or_else(|| {
            format!(
                "P_STAMP_RANK {}: missing compiled branch-current row",
                self.label
            )
        })
    }

    fn storage(self) -> Option<(Store, f64, f64)> {
        match self.law {
            DeviceLaw::Capacitor { value, initial } => Some((Store::Capacitor, value, initial)),
            DeviceLaw::Inductor { value, initial } => Some((Store::Inductor, value, initial)),
            _ => None,
        }
    }

    fn stamp(
        self,
        terminals: &Terminals<'_>,
        plan: &mut StampPlan,
        arithmetic: Arithmetic,
    ) -> Result<()> {
        match self.law {
            DeviceLaw::Resistor(r) => {
                let gain = match arithmetic {
                    Arithmetic::Mixed => {
                        let g = finite(1. / r, "residual BE resistor conductance")?;
                        if g == 0. {
                            return Err(format!(
                                "P_STAMP_RESIDUAL {}: resistor conductance underflows",
                                self.label
                            ));
                        }
                        LinearGain::Fixed(g)
                    }
                    // As in the original DAE assembly, a bad conductance
                    // must not hide an earlier accumulated coefficient error.
                    Arithmetic::Legacy => LinearGain::Resistance(r),
                };
                self.passive_stamp(terminals, plan, self.ends, gain);
            }
            DeviceLaw::Vccs { sense, gain } => {
                self.passive_stamp(terminals, plan, sense, LinearGain::Fixed(gain));
            }
            DeviceLaw::Shockley(law) => {
                let [Some(anode), Some(cathode)] =
                    self.ends.0.map(|node| terminals.potential(node))
                else {
                    return Err(format!(
                        "P_STAMP_DIODE_TOPOLOGY {}: diode terminals must both be nonground",
                        self.label
                    ));
                };
                plan.diode = Some(shockley::Junction {
                    terminals: [anode, cathode],
                    law,
                });
            }
            other => {
                let k = self.auxiliary()?;
                // The real branch current always enters the same oriented KCL
                // rows, including during the authored-state t0 initialization.
                for (node, sign) in self.ends.oriented() {
                    if let Some(row) = terminals.potential(node) {
                        plan.coefficient(row.row(), k.column(), sign, Phase::Both);
                    }
                }
                match other {
                    DeviceLaw::FixedVoltage(v) => {
                        self.stamp_drop(terminals, plan, k.row(), 1., Phase::Both);
                        plan.rhs(k.row(), Rhs::Fixed(v), Phase::Both);
                    }
                    DeviceLaw::CurrentMeter => {
                        self.stamp_drop(terminals, plan, k.row(), 1., Phase::Both);
                    }
                    DeviceLaw::Ccvs {
                        meter,
                        transresistance,
                    } => {
                        self.stamp_drop(terminals, plan, k.row(), 1., Phase::Both);
                        plan.coefficient(k.row(), meter.column(), -transresistance, Phase::Both);
                    }
                    DeviceLaw::Capacitor { value, initial } => {
                        self.stamp_drop(terminals, plan, k.row(), 1., Phase::Both);
                        plan.term(
                            k.row(),
                            k.column(),
                            Coefficient::Step {
                                storage: Store::Capacitor,
                                sign: -1.,
                                value,
                            },
                            Phase::Step,
                        );
                        plan.rhs(k.row(), Rhs::Fixed(initial), Phase::Initial);
                        plan.rhs(k.row(), Rhs::Previous(Store::Capacitor), Phase::Step);
                    }
                    DeviceLaw::Inductor { value, initial } => {
                        plan.coefficient(k.row(), k.column(), 1., Phase::Both);
                        for (node, sign) in self.ends.oriented() {
                            if let Some(v) = terminals.potential(node) {
                                plan.term(
                                    k.row(),
                                    v.column(),
                                    Coefficient::Step {
                                        storage: Store::Inductor,
                                        sign: -sign,
                                        value,
                                    },
                                    Phase::Step,
                                );
                            }
                        }
                        plan.rhs(k.row(), Rhs::Fixed(initial), Phase::Initial);
                        plan.rhs(k.row(), Rhs::Previous(Store::Inductor), Phase::Step);
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }

    fn passive_stamp(
        self,
        terminals: &Terminals<'_>,
        plan: &mut StampPlan,
        sensed: TerminalPair,
        gain: LinearGain,
    ) {
        for (pin, axis) in self.ends.oriented() {
            if let Some(kcl) = terminals.potential(pin) {
                for (probe, sign) in sensed.oriented() {
                    if let Some(v) = terminals.potential(probe) {
                        plan.term(
                            kcl.row(),
                            v.column(),
                            gain.oriented(axis * sign),
                            Phase::Both,
                        );
                    }
                }
            }
        }
    }

    fn stamp_drop(
        self,
        terminals: &Terminals<'_>,
        plan: &mut StampPlan,
        row: Row,
        scale: f64,
        phase: Phase,
    ) {
        for (node, sign) in self.ends.oriented() {
            if let Some(v) = terminals.potential(node) {
                plan.coefficient(row, v.column(), scale * sign, phase);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Both,
    Initial,
    Step,
}

impl Phase {
    fn matches(self, frame: Frame) -> bool {
        match self {
            Self::Both => true,
            Self::Initial => frame.ordinal == 0,
            Self::Step => frame.ordinal != 0,
        }
    }
}

#[derive(Clone, Copy)]
struct Frame {
    ordinal: usize,
    h: f64,
    previous: [f64; 2],
}

impl Frame {
    fn label(self) -> String {
        if self.ordinal == 0 {
            "t0".into()
        } else {
            format!("step {}", self.ordinal)
        }
    }

    fn step_over(self, value: f64) -> Result<f64> {
        Arithmetic::Mixed.step_coefficient(self.ordinal, self.h, value)
    }
}

#[derive(Clone, Copy)]
enum LinearGain {
    Fixed(f64),
    Resistance(f64),
}

impl LinearGain {
    fn oriented(self, sign: f64) -> Coefficient {
        match self {
            Self::Fixed(value) => Coefficient::Fixed(sign * value),
            Self::Resistance(resistance) => Coefficient::Conductance { sign, resistance },
        }
    }
}

#[derive(Clone, Copy)]
enum Coefficient {
    Fixed(f64),
    Conductance {
        sign: f64,
        resistance: f64,
    },
    Step {
        storage: Store,
        sign: f64,
        value: f64,
    },
}

impl Coefficient {
    fn at(self, frame: Frame, legacy_steps: Option<[f64; 2]>) -> Result<f64> {
        match self {
            Self::Fixed(x) => Ok(x),
            Self::Conductance { sign, resistance } => {
                Ok(sign * strict_ratio(1., resistance, "DAE resistor conductance")?)
            }
            Self::Step {
                storage,
                sign,
                value,
            } => {
                let q = if let Some(steps) = legacy_steps {
                    steps[storage.index()]
                } else {
                    frame.step_over(value)?
                };
                Ok(sign * q)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Rhs {
    Fixed(f64),
    Previous(Store),
}

impl Rhs {
    fn at(self, frame: Frame) -> f64 {
        match self {
            Self::Fixed(x) => x,
            Self::Previous(k) => frame.previous[k.index()],
        }
    }
}

/// Compiled component residual F(x) = J x - rhs. Local coefficients determine
/// both real residual and its derivative, not a separate hypothetical model.
struct StampPlan {
    n: usize,
    matrix: Vec<(Row, Column, Coefficient, Phase)>,
    forcing: Vec<(Row, Rhs, Phase)>,
    diode: Option<shockley::Junction>,
}

impl StampPlan {
    fn new(n: usize) -> Self {
        Self {
            n,
            matrix: Vec::new(),
            forcing: Vec::new(),
            diode: None,
        }
    }

    fn term(&mut self, row: Row, col: Column, value: Coefficient, phase: Phase) {
        self.matrix.push((row, col, value, phase));
    }

    fn coefficient(&mut self, row: Row, col: Column, value: f64, phase: Phase) {
        self.term(row, col, Coefficient::Fixed(value), phase);
    }

    fn rhs(&mut self, row: Row, value: Rhs, phase: Phase) {
        self.forcing.push((row, value, phase));
    }

    fn visit_coefficients(
        &self,
        frame: Frame,
        legacy_steps: Option<[f64; 2]>,
        mut emit: impl FnMut(Row, Column, f64) -> Result<()>,
    ) -> Result<()> {
        for &(r, c, term, when) in &self.matrix {
            if when.matches(frame) {
                emit(r, c, term.at(frame, legacy_steps)?)?;
            }
        }
        Ok(())
    }

    fn forcing_at(&self, frame: Frame) -> impl Iterator<Item = (Row, f64)> + '_ {
        self.forcing.iter().filter_map(move |&(r, value, when)| {
            if when.matches(frame) {
                Some((r, value.at(frame)))
            } else {
                None
            }
        })
    }

    fn assemble(
        &self,
        frame: Frame,
        arithmetic: Arithmetic,
        legacy_steps: Option<[f64; 2]>,
    ) -> Result<LinearResidual> {
        let mut eq = LinearResidual {
            n: self.n,
            jacobian: vec![0.; self.n * self.n],
            rhs: vec![0.; self.n],
        };
        self.visit_coefficients(frame, legacy_steps, |r, c, value| {
            add(
                &mut eq.jacobian[r.0 * self.n + c.0],
                value,
                arithmetic.jacobian_label(),
            )
        })?;
        for (r, v) in self.forcing_at(frame) {
            match arithmetic {
                Arithmetic::Mixed => add(&mut eq.rhs[r.0], v, "residual BE forcing value")?,
                // These are exclusive authored/previous-state auxiliary
                // terms. Assignment preserves their binary64 zero sign.
                Arithmetic::Legacy => eq.rhs[r.0] = v,
            }
        }
        Ok(eq)
    }

    /// Evaluate the original authored contributions in stamp order. This is
    /// deliberately separate from the scaled matrix consumed by the solver.
    fn affine_residual(&self, frame: Frame, x: &[f64]) -> Result<Vec<(f64, f64)>> {
        let mut residuals = vec![(0_f64, 0_f64); self.n];
        for &(r, c, term, when) in &self.matrix {
            if when.matches(frame) {
                scatter(
                    &mut residuals[r.0],
                    mul(term.at(frame, None)?, x[c.0], "residual BE affine term")?,
                )?;
            }
        }
        for &(r, value, when) in &self.forcing {
            if when.matches(frame) {
                scatter(&mut residuals[r.0], -value.at(frame))?;
            }
        }
        Ok(residuals)
    }

    fn recertify(&self, frame: Frame, x: &[f64]) -> Result<()> {
        for (i, (v, scale)) in self.affine_residual(frame, x)?.into_iter().enumerate() {
            if !abs_bound(v, scale)? {
                return Err(format!(
                    "P_STAMP_RESIDUAL {}: original affine row {} exceeds its bound",
                    frame.label(),
                    i + 1
                ));
            }
        }
        Ok(())
    }
}

/// Solver boundary: no branch or time-step knowledge.
#[derive(Clone)]
pub(super) struct LinearResidual {
    n: usize,
    jacobian: Vec<f64>,
    rhs: Vec<f64>,
}

impl LinearResidual {
    fn solve(self, label: &str) -> Result<Vec<f64>> {
        let fail = || {
            format!(
                "P_STAMP_RANK {label}: terminal residual Jacobian is singular or ill-conditioned"
            )
        };
        self.solve_scaled(Arithmetic::Mixed, fail)
    }

    pub(super) fn solve_legacy(&self, ordinal: usize) -> Result<Vec<f64>> {
        let fail = || {
            if ordinal == 0 {
                "P_DAE_RANK t0: unreduced initial MNA is singular or ill-conditioned".into()
            } else {
                format!(
                    "P_DAE_RANK step {ordinal}: unreduced backward Euler MNA is singular or ill-conditioned"
                )
            }
        };
        // Keep assembled rows for the legacy original dot-product witness.
        self.clone().solve_scaled(Arithmetic::Legacy, fail)
    }

    pub(super) fn raw_rows(&self) -> (&[f64], &[f64]) {
        (&self.jacobian, &self.rhs)
    }

    fn solve_scaled(self, arithmetic: Arithmetic, fail: impl Fn() -> String) -> Result<Vec<f64>> {
        let mut a = self.jacobian;
        let mut b = self.rhs;
        let mut rows = a.chunks_exact_mut(self.n);
        for rhs in &mut b {
            let row = rows.next().ok_or_else(&fail)?;
            let q = row.iter().map(|x| x.abs()).fold(0., f64::max);
            if q == 0. {
                return Err(fail());
            }
            for x in row {
                *x = arithmetic.normalized(*x, q, false)?;
            }
            *rhs = arithmetic.normalized(*rhs, q, true)?;
        }
        if rows.next().is_some() || !rows.into_remainder().is_empty() {
            return Err(fail());
        }
        let a = Matrix::new(self.n, self.n, a)?;
        let b = Matrix::new(self.n, 1, b)?;
        let x = a.solve(&b).map_err(|_| fail())?;
        if x.values().len() != self.n || x.values().iter().any(|v| !v.is_finite()) {
            return Err(fail());
        }
        Ok(x.values().to_vec())
    }
}

fn scatter(pair: &mut (f64, f64), term: f64) -> Result<()> {
    add(&mut pair.0, term, "residual BE signed physical sum")?;
    add(
        &mut pair.1,
        term.abs(),
        "residual BE absolute physical scale",
    )
}

fn fixed_drop(edges: &[(TerminalPair, f64)], ends: TerminalPair) -> Result<Option<f64>> {
    let [a, b] = ends.0;
    let mut todo = vec![(a, 0.)];
    let mut found = BTreeSet::new();
    while let Some((n, v)) = todo.pop() {
        if !found.insert(n) {
            continue;
        }
        if n == b {
            return Ok(Some(v));
        }
        for &(pair, e) in edges {
            let [p, q] = pair.0;
            if p == n && !found.contains(&q) {
                todo.push((q, finite(v + e, "residual BE ideal path voltage")?));
            } else if q == n && !found.contains(&p) {
                todo.push((p, finite(v - e, "residual BE ideal path voltage")?));
            }
        }
    }
    Ok(None)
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
    if model.dae_be {
        return Err(
            "P_STAMP_TOPOLOGY analysis dae-be: residual BE cannot combine analysis modes".into(),
        );
    }
    if let Some((tag, device)) = shockley::selected(model) {
        return shockley::validate(model, ground, tag, device);
    }
    if let Some(required) = shockley::required_sparse_topology(model) {
        return Err(required.into());
    }
    let forbidden = model
        .controls
        .iter()
        .filter_map(|(tag, c)| c.vccs_terminals().is_none().then_some(tag))
        .chain(model.sensors.keys())
        .chain(model.switches.keys())
        .chain(model.diode.iter().map(|(tag, _)| tag))
        .chain(model.bjt.iter().map(|(tag, _)| tag))
        .chain(
            model
                .branches
                .iter()
                .filter_map(|(tag, b)| matches!(b.device, Element::Sine(_)).then_some(tag)),
        )
        .min();
    if let Some(tag) = forbidden {
        return Err(format!("P_STAMP_TOPOLOGY {tag}: {FORBIDDEN}"));
    }
    let terminals = Terminals::new(model, ground);
    let (mut nr, mut nv, mut nc, mut nl) = (0, 0, 0, 0);
    let mut fixed = Vec::new();
    let (mut c, mut l) = (None, None);
    for (tag, b) in &model.branches {
        let ends = terminals.pair(tag, [b.from.as_str(), b.to.as_str()])?;
        match b.device {
            Element::R(_) => nr += 1,
            Element::V(v) => {
                nv += 1;
                fixed.push((tag.as_str(), ends, v));
            }
            Element::C { initial, .. } => {
                nc += 1;
                c = Some((tag.as_str(), ends, initial));
            }
            Element::L { .. } => {
                nl += 1;
                l = Some((tag.as_str(), ends));
            }
            Element::Sine(_) => return Err(format!("P_STAMP_TOPOLOGY {tag}: {FORBIDDEN}")),
        }
    }
    for (tag, source) in &model.controls {
        let s = source
            .vccs_terminals()
            .ok_or_else(|| format!("P_STAMP_TOPOLOGY {tag}: {FORBIDDEN}"))?;
        terminals.pair(tag, s.output)?;
        terminals.pair(tag, s.sense)?;
    }
    if nc > 1 || nl > 1 || nv + model.controls.len() > SOURCE_LIMIT {
        return Err("P_LIMIT residual BE admits at most one capacitor, one inductor and 16 combined voltage/VCCS sources".into());
    }
    if nr == 0 || nc != 1 || model.controls.is_empty() {
        return Err("P_STAMP_TOPOLOGY residual BE requires at least one positive resistor, exactly one capacitor and at least one VCCS".into());
    }
    let reached = model.reachable(false)?;
    let floating = model
        .nodes
        .iter()
        .filter(|n| !reached.contains(n.as_str()))
        .map(String::as_str)
        .collect::<Vec<_>>();
    if !floating.is_empty() {
        return Err(format!(
            "P_FLOATING no path to {ground}: {}",
            floating.join(", ")
        ));
    }
    let mut ideal = Vec::new();
    for (label, pair, authored) in fixed {
        if let Some(exact_path) = fixed_drop(&ideal, pair)? {
            let diff = authored - exact_path;
            let reason = if diff == 0. {
                "compatible but non-unique"
            } else if abs_bound(diff, authored.abs() + exact_path.abs())? {
                "ambiguous"
            } else {
                "inconsistent"
            };
            return Err(format!(
                "P_STAMP_RANK {label}: {reason} ideal voltage-source cycle"
            ));
        }
        ideal.push((pair, authored));
    }
    if let Some((label, pair, authored)) = c
        && let Some(locked) = fixed_drop(&ideal, pair)?
    {
        let diff = authored - locked;
        if diff == 0. {
            return Err(format!(
                "P_STAMP_CONSTRAINT {label}: initial capacitor voltage is fixed by an ideal source path"
            ));
        }
        if abs_bound(diff, authored.abs() + locked.abs())? {
            return Err(format!(
                "P_STAMP_RANK {label}: ambiguous capacitor initial constraint against fixed source path"
            ));
        }
        return Err(format!(
            "P_STAMP_INITIAL {label}: authored capacitor voltage conflicts with the fixed source path"
        ));
    }
    if let Some((label, pair)) = l {
        let initial_voltage_paths = model.reachable(true)?;
        if pair
            .0
            .into_iter()
            .any(|n| !initial_voltage_paths.contains(terminals.label(n)))
        {
            return Err(format!(
                "P_STAMP_CONSTRAINT {label}: inductor current has no independently anchored initial return path"
            ));
        }
    }
    Ok(())
}

struct Network<'a> {
    terminals: Terminals<'a>,
    components: Vec<Component<'a>>,
    plan: StampPlan,
    storage: [Option<usize>; 2],
}

#[derive(Clone, Copy, Default)]
struct Reading {
    voltage: f64,
    current: f64,
    power: f64,
}

#[derive(Default)]
struct Defects {
    kcl: f64,
    source: f64,
    power: f64,
    initial: [f64; 2],
    be: [f64; 2],
}

impl Defects {
    fn include(&mut self, other: &Self) {
        self.kcl = self.kcl.max(other.kcl);
        self.source = self.source.max(other.source);
        self.power = self.power.max(other.power);
        for i in 0..2 {
            self.initial[i] = self.initial[i].max(other.initial[i]);
            self.be[i] = self.be[i].max(other.be[i]);
        }
    }
}

struct Point {
    state: [f64; 2],
    rates: [f64; 2],
    delta: [f64; 2],
    x: Vec<f64>,
    branches: Vec<Reading>,
    storage: [Reading; 2],
    p_fixed: f64,
    p_controlled: f64,
    p_heat: f64,
    p_diode: f64,
    defects: Defects,
}

impl<'a> Network<'a> {
    fn compile(model: &'a Physics, arithmetic: Arithmetic) -> Result<Self> {
        Self::compile_with_junction(model, arithmetic, None)
    }

    fn compile_with_junction(
        model: &'a Physics,
        arithmetic: Arithmetic,
        junction: Option<(&'a str, &'a diode::Device)>,
    ) -> Result<Self> {
        let ground = model
            .ground
            .as_deref()
            .ok_or("P_GROUND missing electrical reference")?;
        let terminals = Terminals::new(model, ground);
        let mut components = Vec::with_capacity(model.branches.len() + model.controls.len());
        for (label, b) in &model.branches {
            let law = match b.device {
                Element::R(r) => DeviceLaw::Resistor(r),
                Element::V(v) => DeviceLaw::FixedVoltage(v),
                Element::C { value, initial } => DeviceLaw::Capacitor { value, initial },
                Element::L { value, initial } => DeviceLaw::Inductor { value, initial },
                Element::Sine(_) => return Err(arithmetic.unsupported(label)),
            };
            components.push(Component {
                label,
                ends: terminals.pair(label, [&b.from, &b.to])?,
                law,
                current: None,
            });
        }
        for (label, c) in &model.controls {
            let v = c
                .vccs_terminals()
                .ok_or_else(|| arithmetic.unsupported(label))?;
            components.push(Component {
                label,
                ends: terminals.pair(label, v.output)?,
                law: DeviceLaw::Vccs {
                    sense: terminals.pair(label, v.sense)?,
                    gain: v.gain,
                },
                current: None,
            });
        }
        if let Some((label, device)) = junction {
            components.push(Component {
                label,
                ends: terminals.pair(label, device.terminals())?,
                law: DeviceLaw::Shockley(device.law()),
                current: None,
            });
        }
        components.sort_unstable_by_key(|c| c.label);
        if components.windows(2).any(|w| w[0].label == w[1].label) {
            return Err("P_ID duplicate physical branch".into());
        }
        let mut n = terminals.ground.0;
        let mut storage = [None; 2];
        for (i, c) in components.iter_mut().enumerate() {
            if matches!(
                c.law,
                DeviceLaw::FixedVoltage(_)
                    | DeviceLaw::Capacitor { .. }
                    | DeviceLaw::Inductor { .. }
            ) {
                c.current = Some(Unknown(n));
                n += 1;
            }
            if let Some((kind, _, _)) = c.storage() {
                storage[kind.index()] = Some(i);
            }
        }
        let mut plan = StampPlan::new(n);
        for &c in &components {
            c.stamp(&terminals, &mut plan, arithmetic)?;
        }
        Ok(Self {
            terminals,
            components,
            plan,
            storage,
        })
    }

    fn stores(&self) -> [(f64, f64); 2] {
        self.storage.map(|p| {
            p.and_then(|i| self.components[i].storage())
                .map_or((0., 0.), |(_, value, initial)| (value, initial))
        })
    }

    fn reading(&self, x: &[f64], c: Component<'_>) -> Result<Reading> {
        let voltage = self.terminals.raw_drop(x, c.ends)?;
        let current = match c.law {
            DeviceLaw::Resistor(r) => finite(voltage / r, "residual BE resistor current")?,
            DeviceLaw::Vccs { sense, gain } => mul(
                gain,
                self.terminals.raw_drop(x, sense)?,
                "residual BE sensed VCCS current",
            )?,
            DeviceLaw::Shockley(law) => law.current(c.label, voltage)?,
            _ => x[c.auxiliary()?.0],
        };
        let power = mul(voltage, current, "residual BE oriented branch power")?;
        Ok(Reading {
            voltage,
            current,
            power,
        })
    }

    fn solve(&self, frame: Frame) -> Result<Point> {
        let x = self
            .plan
            .assemble(frame, Arithmetic::Mixed, None)?
            .solve(&frame.label())?;
        self.plan.recertify(frame, &x)?;
        self.audit(x, frame)
    }

    fn audit(&self, x: Vec<f64>, frame: Frame) -> Result<Point> {
        let mut p = Point {
            state: [0.; 2],
            rates: [0.; 2],
            delta: [0.; 2],
            branches: Vec::with_capacity(self.components.len()),
            storage: [Reading::default(); 2],
            p_fixed: 0.,
            p_controlled: 0.,
            p_heat: 0.,
            p_diode: 0.,
            defects: Defects::default(),
            x,
        };
        let mut kcl = vec![(0., 0.); self.terminals.names.len()];
        let mut raw_power = (0., 0.);
        for &c in &self.components {
            let v = self.reading(&p.x, c)?;
            if let Some((store, size, initial)) = c.storage() {
                let i = store.index();
                let (state, flow) = match store {
                    Store::Capacitor => (v.voltage, v.current),
                    Store::Inductor => (v.current, v.voltage),
                };
                p.storage[i] = v;
                p.state[i] = state;
                p.rates[i] = finite(flow / size, "residual BE original storage rate")?;
                let (wanted, motion) = if frame.ordinal == 0 {
                    (initial, 0.)
                } else {
                    (
                        frame.previous[i],
                        mul(
                            frame.step_over(size)?,
                            flow,
                            "residual BE original storage increment",
                        )?,
                    )
                };
                let difference = finite(state - wanted, "residual BE original storage difference")?;
                let defect = finite(difference - motion, "residual BE original storage row")?;
                if !abs_bound(defect, state.abs() + wanted.abs() + motion.abs())? {
                    return Err(format!(
                        "P_STAMP_RESIDUAL {} {}: original storage constraint exceeds its bound",
                        frame.label(),
                        c.label
                    ));
                }
                if frame.ordinal == 0 {
                    p.defects.initial[i] = defect.abs();
                } else {
                    p.delta[i] = difference;
                    p.defects.be[i] = defect.abs();
                }
            }
            match c.law {
                DeviceLaw::FixedVoltage(authored) => {
                    let defect =
                        finite(v.voltage - authored, "residual BE fixed voltage constraint")?;
                    if !abs_bound(defect, authored.abs() + v.voltage.abs())? {
                        return Err(format!(
                            "P_STAMP_RESIDUAL {} {}: original fixed voltage constraint exceeds its bound",
                            frame.label(),
                            c.label
                        ));
                    }
                    p.defects.source = p.defects.source.max(defect.abs());
                    add(
                        &mut p.p_fixed,
                        -v.power,
                        "residual BE independent source power",
                    )?;
                }
                DeviceLaw::CurrentMeter | DeviceLaw::Ccvs { .. } => {
                    let target = match c.law {
                        DeviceLaw::Ccvs {
                            meter,
                            transresistance,
                        } => mul(
                            transresistance,
                            p.x[meter.0],
                            "sparse full MNA original CCVS transresistance",
                        )?,
                        _ => 0.,
                    };
                    let defect = finite(
                        v.voltage - target,
                        "sparse full MNA original voltage constraint",
                    )?;
                    if !abs_bound(defect, v.voltage.abs() + target.abs())? {
                        return Err(format!(
                            "P_SPARSE_MNA_RESIDUAL {}: raw meter or CCVS voltage constraint exceeds its bound",
                            c.label
                        ));
                    }
                    p.defects.source = p.defects.source.max(defect.abs());
                    if matches!(c.law, DeviceLaw::Ccvs { .. }) {
                        add(
                            &mut p.p_controlled,
                            -v.power,
                            "sparse full MNA signed CCVS source power",
                        )?;
                    }
                }
                DeviceLaw::Resistor(r) => {
                    let heat = mul(
                        mul(r, v.current, "residual BE resistor RI")?,
                        v.current,
                        "residual BE direct RI^2",
                    )?;
                    if !abs_bound(heat - v.power, heat.abs() + v.power.abs())? {
                        return Err(format!(
                            "P_STAMP_RESIDUAL {} {}: direct resistor heat and branch VI disagree",
                            frame.label(),
                            c.label
                        ));
                    }
                    add(&mut p.p_heat, heat, "residual BE direct resistor heat")?;
                }
                DeviceLaw::Vccs { .. } => {
                    add(
                        &mut p.p_controlled,
                        -v.power,
                        "residual BE signed VCCS source power",
                    )?;
                }
                DeviceLaw::Shockley(_) => {
                    if v.power < 0. {
                        return Err(format!(
                            "P_STAMP_RESIDUAL {} {}: passive Shockley branch power is negative",
                            frame.label(),
                            c.label
                        ));
                    }
                    add(
                        &mut p.p_diode,
                        v.power,
                        "residual BE signed Shockley branch power",
                    )?;
                }
                _ => (),
            }
            for (n, sign) in c.ends.oriented() {
                scatter(&mut kcl[n.0], sign * v.current)?;
            }
            scatter(&mut raw_power, v.power)?;
            p.branches.push(v);
        }
        for (&label, &n) in &self.terminals.ids {
            let (defect, scale) = kcl[n.0];
            if !abs_bound(defect, scale)? {
                return Err(format!(
                    "P_STAMP_RESIDUAL {}: original KCL does not close at {label}",
                    frame.label()
                ));
            }
            p.defects.kcl = p.defects.kcl.max(defect.abs());
        }
        if !abs_bound(raw_power.0, raw_power.1)? {
            return Err(format!(
                "P_STAMP_RESIDUAL {}: original signed branch work does not balance",
                frame.label()
            ));
        }
        p.defects.power = raw_power.0.abs();
        Ok(p)
    }

    fn append_audit(&self, out: &mut String, t: f64, p: &Point) -> Result<()> {
        for (&n, &i) in &self.terminals.ids {
            let v = self.terminals.value(&p.x, i);
            let _ = writeln!(out, "{t},node,{n},,,{v:.24e},,");
        }
        for (c, r) in self.components.iter().zip(&p.branches) {
            let [a, b] = c.ends.0.map(|n| self.terminals.label(n));
            let _ = writeln!(
                out,
                "{t},branch,{},{a},{b},{:.24e},{:.24e},{:.24e}",
                c.label, r.voltage, r.current, r.power
            );
        }
        if out.len() > AUDIT_BYTES {
            return Err("P_LIMIT electrical audit byte budget exceeded".into());
        }
        Ok(())
    }
}

// Old DAE reports use their independent physical audit and output order.
// This is a projection of the shared typed registry, not another topology
// compiler or stamp plan.
pub(super) struct LegacyBranch<'a> {
    pub(super) label: &'a str,
    pub(super) pins: [usize; 2],
    pub(super) slot: Option<usize>,
}

pub(super) struct LegacyLayout<'a> {
    pub(super) ids: BTreeMap<&'a str, usize>,
    pub(super) branches: Vec<LegacyBranch<'a>>,
    pub(super) ground_index: usize,
}

pub(super) struct LegacyPlan {
    plan: StampPlan,
    initial: LinearResidual,
    values: [f64; 2],
}

impl LegacyPlan {
    pub(super) fn compile(model: &Physics) -> Result<(Self, LegacyLayout<'_>)> {
        let network = Network::compile(model, Arithmetic::Legacy)?;
        let values = network.stores().map(|(value, _)| value);
        let layout = LegacyLayout {
            ids: network
                .terminals
                .ids
                .iter()
                .map(|(&label, &node)| (label, node.0))
                .collect(),
            branches: network
                .components
                .iter()
                .map(|c| LegacyBranch {
                    label: c.label,
                    pins: c.ends.0.map(|p| p.0),
                    slot: c.current.map(|k| k.0),
                })
                .collect(),
            ground_index: network.terminals.ground.0,
        };
        let plan = network.plan;
        // The predecessor evaluated its static coefficients in prepare,
        // before work limits and chronological step guards. Keep that order.
        let initial = plan.assemble(
            Frame {
                ordinal: 0,
                h: 0.,
                previous: [0.; 2],
            },
            Arithmetic::Legacy,
            Some([0.; 2]),
        )?;
        Ok((
            Self {
                plan,
                initial,
                values,
            },
            layout,
        ))
    }

    pub(super) fn dimension(&self) -> usize {
        self.plan.n
    }

    pub(super) fn step_coefficients(&self, ordinal: usize, h: f64) -> Result<[f64; 2]> {
        let mut steps = [0.; 2];
        if ordinal > 0 {
            // Preserve the original capacitor-before-inductor guard, including
            // absent storage and rejecting nonzero coefficients lost in h/value.
            for (destination, value) in steps.iter_mut().zip(self.values) {
                if value != 0. {
                    *destination = Arithmetic::Legacy.step_coefficient(ordinal, h, value)?;
                }
            }
        }
        Ok(steps)
    }

    pub(super) fn assemble(
        &self,
        ordinal: usize,
        h: f64,
        previous: [f64; 2],
    ) -> Result<LinearResidual> {
        if ordinal == 0 {
            return Ok(self.initial.clone());
        }
        let coefficients = self.step_coefficients(ordinal, h)?;
        self.plan.assemble(
            Frame {
                ordinal,
                h,
                previous,
            },
            Arithmetic::Legacy,
            Some(coefficients),
        )
    }
}

#[derive(Default)]
struct Ledger {
    initial: f64,
    fixed: f64,
    controlled: f64,
    heat: f64,
    stored: [f64; 2],
    numeric: f64,
    balance: f64,
    max_balance: f64,
}

fn energy(value: f64, x: f64) -> Result<f64> {
    mul(
        mul(0.5 * value, x, "residual BE stored coefficient")?,
        x,
        "residual BE stored energy",
    )
}

impl Ledger {
    fn record(&mut self, frame: Frame, p: &Point, sizes: [f64; 2]) -> Result<()> {
        self.stored = [energy(sizes[0], p.state[0])?, energy(sizes[1], p.state[1])?];
        if frame.ordinal == 0 {
            self.initial = finite(
                self.stored[0] + self.stored[1],
                "residual BE initial energy",
            )?;
        } else {
            for (sum, rate) in [
                (&mut self.fixed, p.p_fixed),
                (&mut self.controlled, p.p_controlled),
                (&mut self.heat, p.p_heat),
            ] {
                add(
                    sum,
                    mul(frame.h, rate, "residual BE signed endpoint work")?,
                    "residual BE accumulated work",
                )?;
            }
            for (value, delta) in sizes.into_iter().zip(p.delta) {
                add(
                    &mut self.numeric,
                    energy(value, delta)?,
                    "residual BE numerical dissipation",
                )?;
            }
        }
        self.balance = finite(
            self.initial + self.fixed + self.controlled
                - self.heat
                - self.stored[0]
                - self.stored[1]
                - self.numeric,
            "residual BE signed energy balance",
        )?;
        let scale = finite(
            self.initial
                + self.fixed.abs()
                + self.controlled.abs()
                + self.heat
                + self.stored[0]
                + self.stored[1]
                + self.numeric,
            "residual BE energy scale",
        )?;
        if self.balance.abs() > 2e-12 + 1e-10 * scale {
            return Err(format!(
                "P_STAMP_RESIDUAL {}: signed energy and numerical dissipation do not balance",
                frame.label()
            ));
        }
        self.max_balance = self.max_balance.max(self.balance.abs());
        Ok(())
    }
}

const TRACES: [(&str, &str); 12] = [
    ("step", "s"),
    ("Vc", "V"),
    ("Ic", "A"),
    ("IL", "A"),
    ("VL", "V"),
    ("E_source_delivered", "J"),
    ("E_controlled_delivered", "J"),
    ("E_resistor", "J"),
    ("E_capacitor", "J"),
    ("E_inductor", "J"),
    ("E_BE_numerical_dissipation", "J"),
    ("E_balance", "J"),
];

pub(super) fn run(model: &Physics) -> Result<PhysicsRun> {
    if let Some((tag, device)) = shockley::selected(model) {
        return shockley::run(model, tag, device);
    }
    if let Some(required) = shockley::required_sparse_topology(model) {
        return Err(required.into());
    }
    let (nominal, end) = model.timing.ok_or("P_TIME missing time declaration")?;
    let times = grid(nominal, end)?;
    let network = Network::compile(model, Arithmetic::Mixed)?;
    let dim = network.plan.n;
    let steps = times.len() - 1;
    if steps > MAX_STEPS
        || dim
            .checked_pow(3)
            .and_then(|x| steps.checked_mul(x))
            .is_none_or(|x| x > MAX_WORK)
    {
        return Err("P_LIMIT residual BE solve work budget exceeded".into());
    }
    if times
        .len()
        .saturating_mul(network.terminals.names.len() + network.components.len())
        > AUDIT_ROWS
    {
        return Err("P_LIMIT electrical audit row budget exceeded".into());
    }
    let sizes = network.stores().map(|(value, _)| value);
    let mut previous = network.stores().map(|(_, initial)| initial);
    let mut intervals = Vec::with_capacity(times.len());
    intervals.push(0.);
    for (k, w) in times.windows(2).enumerate() {
        let h = finite(w[1] - w[0], "residual BE actual time spacing")?;
        if h <= 16. * f64::EPSILON * w[0].abs().max(w[1].abs()) {
            return Err(format!(
                "P_STAMP_STEP {}: interval is too small to certify on the binary64 time grid",
                k + 1
            ));
        }
        let phase = Frame {
            ordinal: k + 1,
            h,
            previous,
        };
        for value in sizes.into_iter().filter(|x| *x > 0.) {
            phase.step_over(value)?;
        }
        intervals.push(h);
    }
    let mut traces = TRACES.map(|(name, unit)| Trace {
        name: name.into(),
        unit: unit.into(),
        values: Vec::with_capacity(times.len()),
    });
    let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
    let mut defects = Defects::default();
    let mut ledger = Ledger::default();
    let mut rates = [0.; 2];
    let mut last = None;
    for (ordinal, (&t, &h)) in times.iter().zip(&intervals).enumerate() {
        let phase = Frame {
            ordinal,
            h,
            previous,
        };
        let point = network.solve(phase)?;
        defects.include(&point.defects);
        if ordinal == 0 {
            rates = point.rates;
        }
        ledger.record(phase, &point, sizes)?;
        for (trace, value) in traces.iter_mut().zip([
            h,
            point.storage[0].voltage,
            point.storage[0].current,
            point.storage[1].current,
            point.storage[1].voltage,
            ledger.fixed,
            ledger.controlled,
            ledger.heat,
            ledger.stored[0],
            ledger.stored[1],
            ledger.numeric,
            ledger.balance,
        ]) {
            trace.values.push(value);
        }
        network.append_audit(&mut audit, t, &point)?;
        previous = point.state;
        last = Some(point);
    }
    let p = last.ok_or("P_STAMP_RESIDUAL missing physical endpoint")?;
    let summary = Summary {
        nominal,
        steps,
        last_step: intervals[steps],
        rates,
        ledger,
        defects,
    };
    let json = network.json(&summary, &p);
    Ok(PhysicsRun {
        waves: Waveforms::new(times, traces.into())?,
        audit,
        json,
    })
}

struct Summary {
    nominal: f64,
    steps: usize,
    last_step: f64,
    rates: [f64; 2],
    ledger: Ledger,
    defects: Defects,
}

impl Network<'_> {
    fn json(&self, s: &Summary, p: &Point) -> String {
        let mut nodes = Vec::with_capacity(self.terminals.names.len());
        for (&name, &n) in &self.terminals.ids {
            nodes.push(format!(
                "{}:{:.24e}",
                quote(name),
                self.terminals.value(&p.x, n)
            ));
        }
        let mut branches = Vec::with_capacity(self.components.len());
        let mut controls = Vec::new();
        for (c, r) in self.components.iter().zip(&p.branches) {
            let [a, b] = c.ends.0.map(|n| self.terminals.label(n));
            branches.push(format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{:.24e},"current_a":{:.24e},"power_w":{:.24e}}}"#,
                quote(c.label),
                quote(a),
                quote(b),
                r.voltage,
                r.current,
                r.power
            ));
            if let DeviceLaw::Vccs { sense, gain } = c.law {
                let [from, to] = sense.0.map(|n| self.terminals.label(n));
                controls.push(format!(
                    r#"{}:{{"kind":"vccs","control_from":{},"control_to":{},"gain":{gain},"gain_unit":"S"}}"#,
                    quote(c.label),quote(from),quote(to)));
            }
        }
        let storage = self.storage.map(|k| {
            let Some(k)=k else { return "null".into(); };
            let c=self.components[k];
            let Some((store,value,initial))=c.storage() else { return "null".into(); };
            let [from,to]=c.ends.0.map(|n| self.terminals.label(n));
            let rate=s.rates[store.index()];
            match store {
                Store::Capacitor => format!(
                    r#"{{"branch":{},"from":{},"to":{},"capacitance_f":{value},"initial_voltage_v":{initial},"initial_dVc_dt_v_per_s":{rate}}}"#,
                    quote(c.label),quote(from),quote(to)),
                Store::Inductor => format!(
                    r#"{{"branch":{},"from":{},"to":{},"inductance_h":{value},"initial_current_a":{initial},"initial_dIL_dt_a_per_s":{rate}}}"#,
                    quote(c.label),quote(from),quote(to)),
            }
        });
        let l = &s.ledger;
        let d = &s.defects;
        format!(
            concat!(
                r#"{{"schema":1,"format":"ruat-physics 1","variant":"mixed_residual_be","status":"unchecked","samples":{},"#,
                r#""solver":{{"kind":"terminal_residual_be","dae_index":1,"unknowns":{},"steps":{},"nominal_step_s":{},"last_step_s":{},"#,
                r#""max_original_kcl_a":{},"max_source_constraint_v":{},"max_initial_c_defect_v":{},"max_initial_l_defect_a":{},"max_be_c_defect_v":{},"max_be_l_defect_a":{}}},"#,
                r#""capacitor":{},"inductor":{},"initial_energy_j":{},"final_source_energy_j":{},"final_controlled_energy_j":{},"final_resistor_energy_j":{},"#,
                r#""final_capacitor_energy_j":{},"final_inductor_energy_j":{},"final_be_numerical_dissipation_j":{},"max_abs_energy_defect_j":{},"#,
                r#""final_voltages_v":{{{}}},"final_branches":{{{}}},"controls":{{{}}}}}"#
            ),
            s.steps + 1,
            self.plan.n,
            s.steps,
            s.nominal,
            s.last_step,
            d.kcl,
            d.source,
            d.initial[0],
            d.initial[1],
            d.be[0],
            d.be[1],
            storage[0],
            storage[1],
            l.initial,
            l.fixed,
            l.controlled,
            l.heat,
            l.stored[0],
            l.stored[1],
            l.numeric,
            l.max_balance,
            nodes.join(","),
            branches.join(","),
            controls.join(",")
        )
    }
}
