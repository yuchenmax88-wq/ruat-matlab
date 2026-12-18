//! Isolated, bounded one-port Shockley DC operating point.
use super::{
    AUDIT_BYTES, AUDIT_ROWS, Element, Physics, PhysicsRun, Result, SOURCE_LIMIT, Trace, Waveforms,
    finite, grid, mul, name, quote, si,
};
use crate::Matrix;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

const BUDGET: usize = 64;
const TRIALS: usize = 32;
const LO: f64 = -200.;
const HI: f64 = 40.;
const PFX: &[&str] = &[
    "", "T", "G", "M", "k", "h", "da", "d", "c", "m", "u", "µ", "μ", "n", "p", "f",
];

#[derive(Debug)]
pub(super) struct Device {
    ends: [String; 2],
    saturation: f64,
    scale: f64,
    iterations: usize,
}

fn direct(tag: &str, quantity: [&str; 2], unit: &str) -> Result<f64> {
    let matches = quantity[1]
        .strip_suffix(unit)
        .is_some_and(|prefix| PFX.contains(&prefix));
    if !matches {
        return Err(format!(
            "P_UNIT {tag}: use direct {unit} or a supported SI prefix"
        ));
    }
    si(quantity[0], quantity[1], unit)
}

impl Device {
    pub(super) fn parse(
        tag: &str,
        ends: [&str; 2],
        sat: [&str; 2],
        scale: [&str; 2],
        budget: Option<&str>,
    ) -> Result<Self> {
        if ends[0] == ends[1] {
            return Err(format!("P_PORT {tag}: identical diode terminals"));
        }
        let ends = [name(ends[0])?, name(ends[1])?];
        let saturation = direct(tag, sat, "A")?;
        let scale = direct(tag, scale, "V")?;
        if !(1e-18..=1e-3).contains(&saturation) || !(0.005..=0.15).contains(&scale) {
            return Err(format!(
                "P_DIODE_RANGE {tag}: Is must be 1e-18 through 1e-3 A and NVT 0.005 through 0.15 V"
            ));
        }
        let iterations = if let Some(raw) = budget {
            if raw.starts_with('0') || !raw.bytes().all(|c| c.is_ascii_digit()) {
                return Err(format!(
                    "P_DIODE_RANGE {tag}: max-iterations must be a canonical integer from 1 through {BUDGET}"
                ));
            }
            raw.parse::<usize>().ok().filter(|n| (1..=BUDGET).contains(n)).ok_or_else(||
                format!("P_DIODE_RANGE {tag}: max-iterations must be a canonical integer from 1 through {BUDGET}"))?
        } else {
            BUDGET
        };
        Ok(Self {
            ends,
            saturation,
            scale,
            iterations,
        })
    }

    fn envelope(&self) -> [f64; 2] {
        self.law().envelope()
    }

    fn current(&self, tag: &str, v: f64) -> Result<f64> {
        self.law().current(tag, v)
    }

    pub(super) fn terminals(&self) -> [&str; 2] {
        [&self.ends[0], &self.ends[1]]
    }

    pub(super) fn budget(&self) -> usize {
        self.iterations
    }

    pub(super) fn law(&self) -> ShockleyLaw {
        ShockleyLaw {
            saturation: self.saturation,
            scale: self.scale,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ShockleyLaw {
    pub(super) saturation: f64,
    pub(super) scale: f64,
}

impl ShockleyLaw {
    pub(super) fn envelope(self) -> [f64; 2] {
        [LO * self.scale, HI * self.scale]
    }

    pub(super) fn current(self, tag: &str, v: f64) -> Result<f64> {
        let [lo, hi] = self.envelope();
        if !(lo..=hi).contains(&v) {
            return Err(format!(
                "P_DIODE_DOMAIN {tag}: bias outside the supported Shockley envelope"
            ));
        }
        mul(
            self.saturation,
            (v / self.scale).exp_m1(),
            "Shockley diode current",
        )
    }

    pub(super) fn current_slope(self, tag: &str, v: f64) -> Result<(f64, f64)> {
        let current = self.current(tag, v)?;
        let slope = mul(
            self.saturation / self.scale,
            (v / self.scale).exp(),
            "Shockley diode slope",
        )?;
        Ok((current, slope))
    }
}

pub(super) fn validate(model: &Physics, tag: &str, d: &Device) -> Result<()> {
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
    let excluded = model
        .controls
        .keys()
        .next()
        .map(|label| (label, "controlled sources"))
        .or_else(|| model.sensors.keys().next().map(|label| (label, "sensors")))
        .or_else(|| {
            model
                .switches
                .keys()
                .next()
                .map(|label| (label, "switches"))
        });
    if let Some((label, kind)) = excluded {
        return Err(format!(
            "P_DIODE_TOPOLOGY {label}: diode DC does not admit {kind}"
        ));
    }
    let port = |label: &str, terminal: &str| {
        if terminal != ground && !model.nodes.contains(terminal) {
            Err(format!(
                "P_PORT {label}: unknown electrical terminal {terminal}"
            ))
        } else {
            Ok(())
        }
    };
    for t in &d.ends {
        port(tag, t)?;
    }
    let (mut nr, mut nv) = (0, 0);
    for (label, b) in &model.branches {
        port(label, &b.from)?;
        port(label, &b.to)?;
        match b.device {
            Element::R(r) => {
                if !(1.0..=1e6).contains(&r) {
                    return Err(format!(
                        "P_DIODE_RANGE {label}: fixed resistors must be 1 through 1e6 ohm in diode DC"
                    ));
                }
                nr += 1;
            }
            Element::V(v) => {
                if v.abs() > 24. {
                    return Err(format!(
                        "P_DIODE_RANGE {label}: fixed voltage source magnitude exceeds 24 V"
                    ));
                }
                nv += 1;
            }
            _ => {
                return Err(format!(
                    "P_DIODE_TOPOLOGY {label}: diode DC does not admit AC or storage"
                ));
            }
        }
    }
    if nv > SOURCE_LIMIT {
        return Err("P_LIMIT at most 16 independent DC voltage sources".into());
    }
    if nr == 0 {
        return Err(format!(
            "P_DIODE_TOPOLOGY {tag}: diode DC requires at least one fixed resistor"
        ));
    }
    // The diode can never supply an otherwise missing ground path.
    let mut seen = BTreeSet::from([ground]);
    loop {
        let count = seen.len();
        for b in model.branches.values() {
            let (a, b) = (b.from.as_str(), b.to.as_str());
            if seen.contains(a) || seen.contains(b) {
                seen.extend([a, b]);
            }
        }
        if seen.len() == count {
            break;
        }
    }
    let missing = model
        .nodes
        .iter()
        .map(String::as_str)
        .filter(|n| !seen.contains(n))
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(format!(
            "P_FLOATING no voltage reference path to {ground}: {}",
            missing.join(", ")
        ));
    }
    Ok(())
}

// Ideal sources alone, with the sign of the authored start-to-end voltage.
// When called below, the accepted edges are a forest, not a free solve.
fn ideal_drop<'a>(
    edges: &[(&'a str, &'a str, f64)],
    from: &'a str,
    to: &str,
) -> Result<Option<f64>> {
    let mut q = BTreeMap::from([(from, 0.)]);
    loop {
        let n = q.len();
        for &(a, b, v) in edges {
            match (q.get(a).copied(), q.get(b).copied()) {
                (Some(a), None) => {
                    q.insert(b, finite(a - v, "ideal DC path")?);
                }
                (None, Some(b)) => {
                    q.insert(a, finite(b + v, "ideal DC path")?);
                }
                _ => (),
            }
        }
        if q.len() == n {
            return Ok(q.get(to).map(|x| -*x));
        }
    }
}

fn edge_ends(nodes: [usize; 2]) -> [(usize, f64); 2] {
    [(nodes[0], 1.), (nodes[1], -1.)]
}

fn dot(row: &[f64], x: &[f64]) -> Result<(f64, f64)> {
    let (mut value, mut scale) = (0., 0.);
    for (&a, &b) in row.iter().zip(x) {
        let term = mul(a, b, "diode network witness term")?;
        value = finite(value + term, "diode network witness sum")?;
        scale = finite(scale + term.abs(), "diode network witness scale")?;
    }
    Ok((value, scale))
}

// Independent backward scale for the *lifted* physical system. Do not relax
// the stricter scalar convergence gate thereby.
fn witness(x: f64, y: f64, scale: f64) -> Result<bool> {
    Ok(finite(x - y, "diode physical residual")?.abs()
        <= 2e-13 + 2e-11 * finite(scale, "diode residual scale")?)
}

fn add(cell: &mut f64, value: f64) -> Result<()> {
    *cell = finite(*cell + value, "diode physical sum")?;
    Ok(())
}

struct Witness {
    v: f64,
    i: f64,
    f: f64,
    slope: f64,
    limit: f64,
}

struct Root {
    proof: Witness,
    iteration_count: usize,
    backtracks: usize,
    evaluations: usize,
}

fn load_line(tag: &str, d: &Device, v: f64, voc: f64, r: f64) -> Result<Witness> {
    let i = d.current(tag, v)?;
    let bias = mul(r, i, "diode port drop")?;
    let f = finite(v - voc + bias, "diode reduced residual")?;
    let slope = finite(
        1. + (r * d.saturation / d.scale) * (v / d.scale).exp(),
        "analytic diode load-line derivative",
    )?;
    let limit = finite(
        2e-15 + 32. * f64::EPSILON * (v.abs() + voc.abs() + bias.abs()),
        "diode reduced residual limit",
    )?;
    Ok(Witness {
        v,
        i,
        f,
        slope,
        limit,
    })
}

fn root(tag: &str, d: &Device, voc: f64, r: f64) -> Result<Root> {
    let [mut lo, mut hi] = d.envelope();
    let left = load_line(tag, d, lo, voc, r)?;
    let right = load_line(tag, d, hi, voc, r)?;
    if left.f > 0. || right.f < 0. {
        return Err(format!(
            "P_DIODE_DOMAIN {tag}: no root in the supported inclusive Shockley envelope"
        ));
    }
    let mut at = load_line(tag, d, 0., voc, r)?;
    let mut evaluations = 3;
    let mut backtracks = 0;
    if left.f == 0. {
        at = left;
    } else if right.f == 0. {
        at = right;
    }
    for iteration_count in 0..=d.iterations {
        if at.f.abs() <= at.limit {
            return Ok(Root {
                proof: at,
                iteration_count,
                backtracks,
                evaluations,
            });
        }
        if iteration_count == d.iterations {
            return Err(format!(
                "P_DIODE_CONVERGENCE {tag}: exhausted {iteration_count} Newton iterations; residual {} V exceeds {} V",
                at.f.abs(),
                at.limit
            ));
        }
        if at.f.is_sign_negative() {
            lo = at.v;
        } else {
            hi = at.v;
        }
        let mut direction = at.f / at.slope;
        let mut next = None;
        for _ in 0..TRIALS {
            let trial = at.v - direction;
            if trial.is_finite() && trial != at.v && trial >= lo && trial <= hi {
                let q = load_line(tag, d, trial, voc, r)?;
                evaluations += 1;
                if q.f.abs() < at.f.abs() {
                    next = Some(q);
                    break;
                }
            }
            backtracks += 1;
            direction *= 0.5;
        }
        at=next.ok_or_else(|| format!("P_DIODE_CONVERGENCE {tag}: no progressing bounded Newton proposal after {TRIALS} trials"))?;
    }
    Err(format!(
        "P_DIODE_CONVERGENCE {tag}: exhausted Newton budget"
    ))
}

struct Reading<'a> {
    ends: [&'a str; 2],
    v: f64,
    i: f64,
    p: f64,
}

struct LandedPort {
    voltage: f64,
    current: f64,
    abs_residual: f64,
    residual_limit: f64,
}

struct Point<'a> {
    nodes: BTreeMap<&'a str, f64>,
    readings: BTreeMap<&'a str, Reading<'a>>,
    delivered: f64,
    resistor: f64,
    diode: f64,
    max_kcl: f64,
    max_power: f64,
    voc: f64,
    rth: f64,
    solution: Root,
    landed: LandedPort,
}

fn solve<'a>(model: &'a Physics, tag: &'a str, d: &'a Device) -> Result<Point<'a>> {
    let ground = model
        .ground
        .as_deref()
        .ok_or("P_GROUND missing electrical reference")?;
    let mut names = model.nodes.iter().map(String::as_str).collect::<Vec<_>>();
    let n = names.len();
    names.push(ground);
    let ids = names
        .iter()
        .enumerate()
        .map(|(i, &s)| (s, i))
        .collect::<BTreeMap<_, _>>();
    let ends = |from: &str, to: &str| [ids[from], ids[to]];
    let inject = edge_ends(ends(&d.ends[0], &d.ends[1]));
    let mut constraints = BTreeMap::new();
    let mut ideal = Vec::new();
    for (label, b) in &model.branches {
        if let Element::V(v) = b.device {
            if let Some(prior) = ideal_drop(&ideal, &b.from, &b.to)? {
                let separation = (v - prior).abs();
                let reason = if separation == 0. {
                    "compatible but non-unique constraints"
                } else if separation > 1e-14 + 64. * f64::EPSILON * (v.abs() + prior.abs()) {
                    "inconsistent constraints"
                } else {
                    "ambiguous ideal voltage constraints"
                };
                return Err(format!(
                    "P_DIODE_RANK {label}: {reason} in ideal voltage-source path"
                ));
            }
            constraints.insert(label.as_str(), n + constraints.len());
            ideal.push((b.from.as_str(), b.to.as_str(), v));
        }
    }
    if ideal_drop(&ideal, &d.ends[0], &d.ends[1])?.is_some() {
        return Err(format!(
            "P_DIODE_CONSTRAINT {tag}: diode voltage is fixed by an ideal voltage-source path"
        ));
    }
    let dim = n + constraints.len();
    let mut a = vec![0.; dim * dim];
    let mut original_rhs = vec![[0.; 2]; dim];
    for (key, b) in &model.branches {
        let physical = edge_ends(ends(&b.from, &b.to));
        match b.device {
            Element::R(r) => {
                let g = r.recip();
                for (i, s) in physical {
                    for (j, t) in physical {
                        if i < n && j < n {
                            add(&mut a[i * dim + j], s * t * g)?;
                        }
                    }
                }
            }
            Element::V(v) => {
                let offset = constraints[key.as_str()];
                for (i, s) in physical {
                    if i < n {
                        add(&mut a[i * dim + offset], s)?;
                        add(&mut a[offset * dim + i], s)?;
                    }
                }
                original_rhs[offset][0] = v;
            }
            _ => {
                return Err(format!(
                    "P_DIODE_TOPOLOGY {key}: unsupported device in diode DC"
                ));
            }
        }
    }
    for (i, s) in inject {
        if i < n {
            original_rhs[i][1] = s;
        }
    }
    // One matrix and two independent columns: fixed bias and a unit
    // port injection. This is not subtraction of two biased solves.
    let mut scaled = a.clone();
    let mut rhs = original_rhs.clone();
    for (row, r) in scaled.chunks_exact_mut(dim).zip(&mut rhs) {
        let h = row.iter().copied().map(f64::abs).fold(0., f64::max);
        if h <= 0. {
            return Err(format!("P_DIODE_RANK {tag}: empty linear background row"));
        }
        for x in row {
            *x = finite(*x / h, "diode background row scaling")?;
        }
        for x in r {
            *x = finite(*x / h, "diode background RHS scaling")?;
        }
    }
    let response = Matrix::new(dim, dim, scaled)?
        .solve(&Matrix::new(dim, 2, rhs.into_iter().flatten().collect())?)
        .map_err(|_| {
            format!("P_DIODE_RANK {tag}: linear background is ambiguous or ill-conditioned")
        })?;
    let (response, tail) = response.values().as_chunks::<2>();
    if response.len() != dim || !tail.is_empty() {
        return Err(format!(
            "P_DIODE_RANK {tag}: invalid solved background shape"
        ));
    }
    let base = response.iter().map(|r| r[0]).collect::<Vec<_>>();
    let unit = response.iter().map(|r| r[1]).collect::<Vec<_>>();
    for (row, target) in a.chunks_exact(dim).zip(&original_rhs) {
        for (r, b) in [(&base, target[0]), (&unit, target[1])] {
            let (raw, scale) = dot(row, r)?;
            if !witness(raw, b, scale + b.abs())? {
                return Err(format!(
                    "P_DIODE_RANK {tag}: open or unit-port basis residual exceeds bound"
                ));
            }
        }
    }
    let [from, to] = ends(&d.ends[0], &d.ends[1]);
    let voltage = |x: &[f64], i| if i == n { 0. } else { x[i] };
    let voc = finite(
        voltage(&base, from) - voltage(&base, to),
        "diode open-circuit port voltage",
    )?;
    let rth = finite(
        voltage(&unit, from) - voltage(&unit, to),
        "diode port resistance",
    )?;
    if !(1e-6..=32e6).contains(&rth) {
        return Err(format!(
            "P_DIODE_CONSTRAINT {tag}: positive port resistance outside the bounded 1e-6 through 32e6 ohm range"
        ));
    }
    let solution = root(tag, d, voc, rth)?;
    // x0 and u solve the original independent bias and unit port current.
    // u/Rth has unit terminal drop. Land in voltage coordinates instead of
    // subtracting Rth*I(v*) from Voc, which feeds the scalar residual back
    // through the exponential law. Two fused operations limit cancellation:
    // x(v*) = [x0 - (u/Rth)*Voc] + (u/Rth)*v*.
    let affine = base
        .iter()
        .zip(&unit)
        .map(|(&bias, &port)| {
            let per_volt = finite(port / rth, "diode voltage-constrained port basis")?;
            let zero = finite((-per_volt).mul_add(voc, bias), "diode zero-drop state")?;
            finite(
                per_volt.mul_add(solution.proof.v, zero),
                "diode voltage-constrained state",
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut accepted: Option<(Vec<f64>, LandedPort)> = None;
    let mut consider = |candidate: Vec<f64>| -> Result<()> {
        let v = finite(
            voltage(&candidate, from) - voltage(&candidate, to),
            "raw diode terminal drop",
        )?;
        let [lo, hi] = d.envelope();
        if !(lo..=hi).contains(&v) {
            return Ok(());
        }
        let i = d.current(tag, v)?;
        let ri = mul(rth, i, "raw diode port drop")?;
        let abs_residual = finite(v - voc + ri, "raw diode reduced residual")?.abs();
        let residual_limit = finite(
            2e-15 + 32. * f64::EPSILON * (v.abs() + voc.abs() + ri.abs()),
            "raw diode reduced residual limit",
        )?;
        if abs_residual > residual_limit
            || !witness(v, solution.proof.v, v.abs() + solution.proof.v.abs())?
            || !witness(i, solution.proof.i, i.abs() + solution.proof.i.abs())?
        {
            return Ok(());
        }
        for (row, &[bias, port]) in a.chunks_exact(dim).zip(&original_rhs) {
            let (physical, scale) = dot(row, &candidate)?;
            let sink = mul(port, i, "actual diode nodal current")?;
            if !witness(
                finite(physical + sink, "diode original equation sum")?,
                bias,
                scale + bias.abs() + sink.abs(),
            )? {
                return Ok(());
            }
        }
        if accepted
            .as_ref()
            .is_none_or(|(_, last)| abs_residual < last.abs_residual)
        {
            accepted = Some((
                candidate,
                LandedPort {
                    voltage: v,
                    current: i,
                    abs_residual,
                    residual_limit,
                },
            ));
        }
        Ok(())
    };
    consider(affine.clone())?;
    // At most one alternate representation per terminal. Never move ground
    // or its ideal-source component. Translate a movable ideal component
    // together, not a lone member. This does not solve another circuit or
    // take another Newton step; every candidate is tested against A and the
    // actual Shockley law, and the physical branch ledger below is unchanged.
    for (anchor, other, orientation) in [(from, to, 1_f64), (to, from, -1_f64)] {
        let label = names[anchor];
        if ideal_drop(&ideal, label, ground)?.is_some() {
            continue;
        }
        let target = finite(
            orientation.mul_add(solution.proof.v, voltage(&affine, other)),
            "anchored diode terminal potential",
        )?;
        let delta = finite(target - affine[anchor], "diode component translation")?;
        if delta == 0. {
            continue;
        }
        let mut alternate = affine.clone();
        alternate[anchor] = target;
        for (node, &name) in names[..n].iter().enumerate() {
            if node != anchor && ideal_drop(&ideal, label, name)?.is_some() {
                alternate[node] =
                    finite(alternate[node] + delta, "translated ideal-source component")?;
            }
        }
        consider(alternate)?;
    }
    let (x, landed) = accepted.ok_or_else(|| format!(
        "P_DIODE_RESIDUAL {tag}: no representable raw diode terminal state met the original residual bounds"
    ))?;
    let drop = |p, q| {
        finite(
            voltage(&x, p) - voltage(&x, q),
            "original oriented diode-circuit voltage",
        )
    };
    let (v_d, i_d) = (landed.voltage, landed.current);

    let mut readings = BTreeMap::new();
    let mut balances = vec![(0., 0.); n + 1];
    let (mut delivered, mut total_heat, mut passive, mut power_scale) = (0., 0., 0., 0.);
    let mut audit = |label: &'a str, pair: [&'a str; 2], v: f64, i: f64, p: f64| -> Result<()> {
        for (node, sign) in edge_ends(ends(pair[0], pair[1])) {
            add(&mut balances[node].0, sign * i)?;
            add(&mut balances[node].1, i.abs())?;
        }
        add(&mut passive, p)?;
        add(&mut power_scale, p.abs())?;
        readings.insert(
            label,
            Reading {
                ends: pair,
                v,
                i,
                p,
            },
        );
        Ok(())
    };
    for (label, b) in &model.branches {
        let [p, q] = ends(&b.from, &b.to);
        let v = drop(p, q)?;
        let i = match b.device {
            Element::R(r) => {
                let i = finite(v / r, "original resistor current")?;
                if i == 0. && v != 0. {
                    return Err(format!("P_NUMERIC {label}: resistor current underflows"));
                }
                add(
                    &mut total_heat,
                    mul(
                        mul(r, i, "diode circuit resistor RI")?,
                        i,
                        "diode circuit resistor RI^2",
                    )?,
                )?;
                i
            }
            Element::V(target) => {
                if !witness(
                    v,
                    target,
                    voltage(&x, p).abs() + voltage(&x, q).abs() + target.abs(),
                )? {
                    return Err(format!(
                        "P_DIODE_RESIDUAL {label}: original fixed-source voltage mismatch"
                    ));
                }
                x[constraints[label.as_str()]]
            }
            _ => {
                return Err(format!(
                    "P_DIODE_TOPOLOGY {label}: unsupported device in diode DC"
                ));
            }
        };
        let p = mul(v, i, "oriented DC branch power")?;
        if matches!(b.device, Element::V(_)) {
            add(&mut delivered, -p)?;
        }
        audit(label, [&b.from, &b.to], v, i, p)?;
    }
    let diode_heat = mul(v_d, i_d, "diode passive dissipation")?;
    if diode_heat < 0. {
        return Err(format!(
            "P_DIODE_RESIDUAL {tag}: Shockley branch must not generate power"
        ));
    }
    audit(tag, [&d.ends[0], &d.ends[1]], v_d, i_d, diode_heat)?;
    let mut max_kcl = 0_f64;
    for (&node, (sum, scale)) in names.iter().zip(balances) {
        if !witness(sum, 0., scale)? {
            return Err(format!(
                "P_DIODE_RESIDUAL {tag}: original KCL mismatch at {node}"
            ));
        }
        max_kcl = max_kcl.max(sum.abs());
    }
    let heat = finite(total_heat + diode_heat, "total passive dissipation")?;
    let budget = finite(power_scale + heat + delivered.abs(), "diode power scale")?;
    if !witness(passive, 0., budget)? || !witness(delivered, heat, budget)? {
        return Err(format!(
            "P_DIODE_RESIDUAL {tag}: original signed branch power does not balance"
        ));
    }
    Ok(Point {
        nodes: ids.into_iter().map(|(s, i)| (s, voltage(&x, i))).collect(),
        readings,
        delivered,
        resistor: total_heat,
        diode: diode_heat,
        max_kcl,
        max_power: passive.abs().max((delivered - heat).abs()),
        voc,
        rth,
        solution,
        landed,
    })
}

pub(super) fn run(model: &Physics, tag: &str, d: &Device) -> Result<PhysicsRun> {
    let (step, end) = model.timing.ok_or("P_TIME missing time")?;
    let times = grid(step, end)?;
    if times
        .len()
        .saturating_mul(model.nodes.len() + model.branches.len() + 2)
        > AUDIT_ROWS
    {
        return Err("P_LIMIT electrical audit row budget exceeded".into());
    }
    let p = solve(model, tag, d)?;
    // Diode node voltages use additional decimal digits in both outputs.
    // A reader subtracting two decimal endpoints should not lose the
    // physical differential just because a shortest f64 spelling rounds
    // each endpoint differently. These are the same original f64 bits.
    let mut nodes_on_wire = Vec::with_capacity(p.nodes.len());
    for (&label, &value) in &p.nodes {
        let text = format!("{value:.24e}");
        if text.parse::<f64>().ok().map(f64::to_bits) != Some(value.to_bits()) {
            return Err(format!(
                "P_DIODE_RESIDUAL {tag}: node {label} cannot roundtrip on the diode wire"
            ));
        }
        nodes_on_wire.push((label, text));
    }
    let mut traces = [
        ("P_source_delivered", "W"),
        ("P_resistor", "W"),
        ("P_diode", "W"),
        ("P_balance", "W"),
        ("E_source_delivered", "J"),
        ("E_resistor", "J"),
        ("E_diode", "J"),
        ("E_balance", "J"),
    ]
    .map(|(name, unit)| Trace {
        name: name.into(),
        unit: unit.into(),
        values: Vec::with_capacity(times.len()),
    });
    let power = finite(
        p.delivered - p.resistor - p.diode,
        "original diode power ledger",
    )?;
    let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
    let mut max_energy = 0_f64;
    let mut terminal_energies = [0.; 3];
    for &t in &times {
        terminal_energies = [
            mul(t, p.delivered, "diode circuit source energy")?,
            mul(t, p.resistor, "diode circuit resistor energy")?,
            mul(t, p.diode, "diode energy")?,
        ];
        let [source, resistor, diode] = terminal_energies;
        let balance = finite(source - resistor - diode, "original diode energy ledger")?;
        if !witness(balance, 0., source.abs() + resistor + diode)? {
            return Err(format!(
                "P_DIODE_RESIDUAL {tag}: original energy ledger did not close"
            ));
        }
        max_energy = max_energy.max(balance.abs());
        for (trace, value) in traces.iter_mut().zip([
            p.delivered,
            p.resistor,
            p.diode,
            power,
            source,
            resistor,
            diode,
            balance,
        ]) {
            trace.values.push(value);
        }
        for (label, v) in &nodes_on_wire {
            let _ = writeln!(audit, "{t},node,{label},,,{v},,");
        }
        for (label, r) in &p.readings {
            let [a, b] = r.ends;
            let _ = writeln!(audit, "{t},branch,{label},{a},{b},{},{},{}", r.v, r.i, r.p);
        }
        if audit.len() > AUDIT_BYTES {
            return Err("P_LIMIT electrical audit byte budget exceeded".into());
        }
    }
    let nodes = nodes_on_wire
        .iter()
        .map(|(name, v)| format!("{}:{v}", quote(name)))
        .collect::<Vec<_>>()
        .join(",");
    let branches = p
        .readings
        .iter()
        .map(|(name, r)| {
            format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{},"current_a":{},"power_w":{}}}"#,
                quote(name),
                quote(r.ends[0]),
                quote(r.ends[1]),
                r.v,
                r.i,
                r.p
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let solver = &p.solution;
    let json = format!(
        concat!(
            r#"{{"schema":1,"format":"ruat-physics 1","variant":"nonlinear_diode_dc","status":"unchecked","samples":{},"#,
            r#""diodes":{{{}:{{"kind":"shockley","from":{},"to":{},"saturation_current_a":{},"voltage_scale_v":{}}}}},"#,
            r#""solver":{{"kind":"damped_newton_load_line","iterations":{},"backtracks":{},"trial_evaluations":{},"iteration_limit":{},"#,
            r#""final_abs_residual_v":{},"residual_limit_v":{},"open_circuit_voltage_v":{},"port_resistance_ohm":{}}},"#,
            r#""capacitor":null,"inductor":null,"initial_energy_j":0,"source_delivered_power_w":{},"resistor_power_w":{},"diode_power_w":{},"#,
            r#""max_kcl_a":{},"max_abs_power_balance_w":{},"max_abs_energy_defect_j":{},"#,
            r#""final_source_energy_j":{},"final_resistor_energy_j":{},"final_diode_energy_j":{},"final_voltages_v":{{{}}},"final_branches":{{{}}}}}"#
        ),
        times.len(),
        quote(tag),
        quote(&d.ends[0]),
        quote(&d.ends[1]),
        d.saturation,
        d.scale,
        solver.iteration_count,
        solver.backtracks,
        solver.evaluations,
        d.iterations,
        p.landed.abs_residual,
        p.landed.residual_limit,
        p.voc,
        p.rth,
        p.delivered,
        p.resistor,
        p.diode,
        p.max_kcl,
        p.max_power,
        max_energy,
        terminal_energies[0],
        terminal_energies[1],
        terminal_energies[2],
        nodes,
        branches
    );
    Ok(PhysicsRun {
        waves: Waveforms::new(times, traces.into())?,
        audit,
        json,
    })
}
