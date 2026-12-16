//! Bounded reciprocal Ebers-Moll NPN on two explicitly authored DC feeds.
//! Newton operates on the original binary64 base and collector potentials.
use super::{
    AUDIT_BYTES, AUDIT_ROWS, Branch, Element, Physics, PhysicsRun, Result, Trace, Waveforms,
    finite, grid, mul, name, quote, si,
};
use std::{collections::BTreeMap, fmt::Write as _};

const MAX: usize = 64;
const TRIALS: usize = 32;
const LOW: f64 = -200.;
const HIGH: f64 = 40.;
const PFX: &[&str] = &[
    "", "T", "G", "M", "k", "h", "da", "d", "c", "m", "u", "µ", "μ", "n", "p", "f",
];
const PIN: [&str; 3] = ["collector", "base", "emitter"];
const MIXED: &str = "NPN admits only fixed resistors and independent DC voltage sources";

#[derive(Debug)]
pub(super) struct Device {
    ends: [String; 3],
    saturation: f64,
    scale: f64,
    alpha: [f64; 2],
    budget: usize,
}

fn is_direct(unit: &str, base: &str) -> bool {
    unit.strip_suffix(base)
        .is_some_and(|prefix| PFX.contains(&prefix))
}

impl Device {
    pub(super) fn parse(
        label: &str,
        ends: [&str; 3],
        args: [[&str; 2]; 4],
        budget: Option<&str>,
    ) -> Result<Self> {
        let [c, b, e] = ends;
        if c == b || c == e || b == e {
            return Err(format!("P_PORT {label}: identical electrical terminals"));
        }
        let ends = [name(c)?, name(b)?, name(e)?];
        let [sat, scale, af, ar] = args;
        if !is_direct(sat[1], "A") || !is_direct(scale[1], "V") || af[1] != "1" || ar[1] != "1" {
            return Err(format!(
                "P_UNIT {label}: use direct A and V units and literal 1 for both alphas"
            ));
        }
        let saturation = si(sat[0], sat[1], "A")?;
        let scale = si(scale[0], scale[1], "V")?;
        let alpha = [si(af[0], af[1], "1")?, si(ar[0], ar[1], "1")?];
        if !(1e-18..=1e-5).contains(&saturation) {
            return Err(format!(
                "P_BJT_RANGE {label}: saturation current must be in [1e-18, 1e-5] A"
            ));
        }
        if !(0.005..=0.1).contains(&scale) {
            return Err(format!(
                "P_BJT_RANGE {label}: voltage scale must be in [0.005, 0.1] V"
            ));
        }
        if alpha.iter().any(|x| !(0.05..=0.999).contains(x)) {
            return Err(format!(
                "P_BJT_RANGE {label}: alpha_F and alpha_R must be in [0.05, 0.999]"
            ));
        }
        let budget = if let Some(raw) = budget {
            let error = || {
                format!(
                    "P_BJT_RANGE {label}: max-iterations must be a canonical integer from 1 to 64"
                )
            };
            if raw.starts_with('0') || !raw.bytes().all(|c| c.is_ascii_digit()) {
                return Err(error());
            }
            raw.parse::<usize>()
                .ok()
                .filter(|n| (1..=MAX).contains(n))
                .ok_or_else(error)?
        } else {
            MAX
        };
        Ok(Self {
            ends,
            saturation,
            scale,
            alpha,
            budget,
        })
    }

    fn envelope(&self) -> [f64; 2] {
        [LOW * self.scale, HIGH * self.scale]
    }
}

#[derive(Clone, Copy)]
struct Feed<'a> {
    pin: &'a str,
    rail: &'a str,
    source: &'a str,
    resistance: f64,
    bias: f64,
}

struct Topology<'a> {
    ground: &'a str,
    base: Feed<'a>,
    collector: Feed<'a>,
}

fn touches(b: &Branch, n: &str) -> bool {
    b.from == n || b.to == n
}

fn feed<'a>(
    model: &'a Physics,
    label: &str,
    ground: &str,
    device: &'a Device,
    pin: usize,
) -> Result<Feed<'a>> {
    let node = device.ends[pin].as_str();
    let error = || {
        format!(
            "P_BJT_TOPOLOGY {label}: {} must have its own resistive feed from a grounded voltage rail",
            PIN[pin]
        )
    };
    if model
        .branches
        .values()
        .any(|b| matches!(b.device, Element::V(_)) && touches(b, node))
    {
        return Err(error());
    }
    let mut feeds = model.branches.values().filter_map(|b| {
        let Element::R(r) = b.device else { return None };
        if b.from == node {
            Some((b.to.as_str(), r))
        } else if b.to == node {
            Some((b.from.as_str(), r))
        } else {
            None
        }
    });
    let Some((rail, resistance)) = feeds.next() else {
        return Err(error());
    };
    if feeds.next().is_some() || device.ends.iter().any(|n| n == rail) {
        return Err(error());
    }
    let mut sources = model.branches.iter().filter_map(|(id, b)| {
        let Element::V(v) = b.device else { return None };
        if b.from == rail && b.to == ground {
            Some((id.as_str(), v))
        } else if b.to == rail && b.from == ground {
            Some((id.as_str(), -v))
        } else {
            None
        }
    });
    let Some((source, bias)) = sources.next() else {
        return Err(error());
    };
    if sources.next().is_some() {
        return Err(error());
    }
    Ok(Feed {
        pin: node,
        rail,
        source,
        resistance,
        bias,
    })
}

fn topology<'a>(model: &'a Physics, label: &str, dev: &'a Device) -> Result<Topology<'a>> {
    let ground = model
        .ground
        .as_deref()
        .ok_or("P_GROUND missing electrical reference")?;
    if model.timing.is_none() {
        return Err("P_TIME missing time declaration".into());
    }
    if model.nodes.contains(ground) {
        return Err(format!("P_ID ground {ground} is also declared as a node"));
    }
    let port = |tag: &str, n: &str| {
        if n == ground || model.nodes.contains(n) {
            Ok(())
        } else {
            Err(format!("P_PORT {tag}: unknown electrical terminal {n}"))
        }
    };
    for n in &dev.ends {
        port(label, n)?;
    }
    if model.branches.contains_key(label)
        || model.controls.contains_key(label)
        || model.sensors.contains_key(label)
        || model.switches.contains_key(label)
        || model.diode.as_ref().is_some_and(|(id, _)| id == label)
    {
        return Err(format!("P_ID duplicate branch {label}"));
    }
    for (id, b) in &model.branches {
        port(id, &b.from)?;
        port(id, &b.to)?;
    }
    if model.dae_be {
        return Err(format!(
            "P_BJT_TOPOLOGY {label}: NPN does not admit backward Euler"
        ));
    }
    let excluded = model
        .branches
        .iter()
        .find(|(_, b)| !matches!(b.device, Element::R(_) | Element::V(_)))
        .map(|(id, _)| id)
        .or_else(|| model.controls.keys().next())
        .or_else(|| model.sensors.keys().next())
        .or_else(|| model.switches.keys().next())
        .or_else(|| model.diode.as_ref().map(|(id, _)| id));
    if let Some(id) = excluded {
        return Err(format!("P_BJT_TOPOLOGY {id}: {MIXED}"));
    }
    if dev.ends[2] != ground {
        return Err(format!(
            "P_BJT_TOPOLOGY {label}: emitter must be the declared electrical reference"
        ));
    }
    let (mut nr, mut nv) = (0, 0);
    for (id, b) in &model.branches {
        match b.device {
            Element::R(r) => {
                nr += 1;
                if !(1. ..=1e9).contains(&r) {
                    return Err(format!("P_BJT_RANGE {id}: resistor outside [1, 1e9] ohm"));
                }
            }
            Element::V(v) => {
                nv += 1;
                if v.abs() > 24. {
                    return Err(format!(
                        "P_BJT_RANGE {id}: fixed rail magnitude exceeds 24 V"
                    ));
                }
            }
            _ => return Err(format!("P_BJT_TOPOLOGY {id}: {MIXED}")),
        }
    }
    if model.nodes.len() != 4 || nr != 2 || nv != 2 {
        return Err(format!(
            "P_BJT_TOPOLOGY {label}: require exactly two separate resistor feeds and two independent grounded DC rails"
        ));
    }
    let base = feed(model, label, ground, dev, 1)?;
    let collector = feed(model, label, ground, dev, 0)?;
    if base.rail == collector.rail {
        return Err(format!(
            "P_BJT_TOPOLOGY {label}: base and collector bias rails must be distinct"
        ));
    }
    Ok(Topology {
        ground,
        base,
        collector,
    })
}

pub(super) fn validate(model: &Physics, label: &str, dev: &Device) -> Result<()> {
    topology(model, label, dev).map(|_| ())
}

fn exceeded(defect: f64, scale: f64, absolute: f64, relative_epsilon: f64) -> bool {
    !defect.is_finite()
        || !scale.is_finite()
        || defect.abs() > absolute + relative_epsilon * f64::EPSILON * scale
}

fn domain_check(t: &Topology<'_>, d: &Device, label: &str) -> Result<()> {
    // These are monotone whole-box exclusions, not trial failures. At a
    // collector root H(Vbc) = K(Vbe), with strictly increasing H and K.
    let [lo, hi] = d.envelope();
    let il = d.saturation * LOW.exp_m1();
    let ih = d.saturation * HIGH.exp_m1();
    let amb = [
        (1. / d.alpha[0] - 1.) + (1. / d.alpha[1] - 1.),
        1. / d.alpha[1],
    ];
    let rb = t.base.resistance;
    let rc = t.collector.resistance;
    let ub = t.base.bias;
    let uc = t.collector.bias;
    let bl = lo - ub + rb * amb[0] * il;
    let bh = hi - ub + rb * amb[0] * ih;
    let hl = lo + rc * amb[1] * il;
    let hh = hi + rc * amb[1] * ih;
    let kl = lo - uc + rc * il;
    let kh = hi - uc + rc * ih;
    let strictly_above = |a: f64, b: f64, scale: f64| a > b && exceeded(a - b, scale, 2e-15, 128.);
    if strictly_above(bl, 0., lo.abs() + ub.abs() + (rb * amb[0] * il).abs())
        || strictly_above(0., bh, hi.abs() + ub.abs() + (rb * amb[0] * ih).abs())
        || strictly_above(
            kl,
            hh,
            lo.abs() + uc.abs() + (rc * il).abs() + hi.abs() + (rc * amb[1] * ih).abs(),
        )
        || strictly_above(
            hl,
            kh,
            lo.abs() + (rc * amb[1] * il).abs() + hi.abs() + uc.abs() + (rc * ih).abs(),
        )
    {
        return Err(format!(
            "P_BJT_DOMAIN {label}: no admissible root in the declared junction-voltage box"
        ));
    }
    Ok(())
}

struct Trial {
    raw: [f64; 2],      // base, collector, always actual landed potentials
    junction: [f64; 2], // BE, BC, computed from those raw potentials
    transport: [f64; 2],
    derivative: [f64; 2],
    pins: [f64; 3],
    residual: [f64; 2],
    scale: [f64; 2],
    merit: f64,
}

fn electrical(t: &Topology<'_>, d: &Device, raw: [f64; 2]) -> Result<Option<Trial>> {
    let [base, collector] = raw;
    let junction = [base, base - collector];
    let [lo, hi] = d.envelope();
    if !collector.is_finite() || junction.iter().any(|x| !(lo..=hi).contains(x)) {
        return Ok(None);
    }
    let [x, y] = junction.map(|v| v / d.scale);
    if !(LOW..=HIGH).contains(&x) || !(LOW..=HIGH).contains(&y) {
        return Ok(None);
    }
    let [ifwd, irev] = [
        mul(d.saturation, x.exp_m1(), "NPN forward transport")?,
        mul(d.saturation, y.exp_m1(), "NPN reverse transport")?,
    ];
    let derivative = [
        finite((d.saturation / d.scale) * x.exp(), "NPN forward derivative")?,
        finite((d.saturation / d.scale) * y.exp(), "NPN reverse derivative")?,
    ];
    let [inv_f, inv_r] = d.alpha.map(f64::recip);
    let [bf, br] = [
        mul(inv_f - 1., ifwd, "NPN forward base current")?,
        mul(inv_r - 1., irev, "NPN reverse base current")?,
    ];
    let irr = mul(inv_r, irev, "NPN reverse collector current")?;
    let ife = mul(inv_f, ifwd, "NPN forward emitter current")?;
    let pins = [
        finite(ifwd - irr, "NPN collector current")?,
        finite(bf + br, "NPN base current")?,
        finite(irev - ife, "NPN emitter current")?,
    ];
    let residual = [
        finite(
            (base - t.base.bias) + mul(t.base.resistance, pins[1], "NPN base load")?,
            "NPN base load-line residual",
        )?,
        finite(
            (collector - t.collector.bias)
                + mul(t.collector.resistance, pins[0], "NPN collector load")?,
            "NPN collector load-line residual",
        )?,
    ];
    let scale = [
        finite(
            base.abs() + t.base.bias.abs() + t.base.resistance * (bf.abs() + br.abs()),
            "NPN base load scale",
        )?,
        finite(
            collector.abs()
                + t.collector.bias.abs()
                + t.collector.resistance * (ifwd.abs() + irr.abs()),
            "NPN collector load scale",
        )?,
    ];
    // Fixed row scales used only to accept damped steps, never to certify KCL.
    let merit =
        (residual[0] / (1. + t.base.bias.abs())).hypot(residual[1] / (1. + t.collector.bias.abs()));
    Ok(Some(Trial {
        raw,
        junction,
        transport: [ifwd, irev],
        derivative,
        pins,
        residual,
        scale,
        merit,
    }))
}

impl Trial {
    fn converged(&self) -> bool {
        self.residual
            .iter()
            .zip(self.scale)
            .all(|(&r, a)| !exceeded(r, a, 2e-15, 64.))
    }

    fn direction(&self, t: &Topology<'_>, d: &Device, label: &str) -> Result<[f64; 2]> {
        let [df, dr] = self.derivative;
        let f = 1. + t.base.resistance * (1. / d.alpha[0] - 1.) * df;
        let r = t.base.resistance * (1. / d.alpha[1] - 1.) * dr;
        let fc = t.collector.resistance * df;
        let rc = t.collector.resistance * dr / d.alpha[1];
        // J = [[f+r, -r], [fc-rc, 1+rc]]. Expand det without subtracting
        // large terms: f(1+rc) + r(1+fc) is strictly positive.
        let det = f * (1. + rc) + r * (1. + fc);
        if !det.is_finite() || det <= 0. {
            return Err(format!(
                "P_BJT_RESIDUAL {label}: uncertified original Newton determinant"
            ));
        }
        let [fb, fc0] = self.residual;
        Ok([
            finite(
                (-fb * (1. + rc) - r * fc0) / det,
                "NPN Newton base direction",
            )?,
            finite(
                ((fc - rc) * fb - (f + r) * fc0) / det,
                "NPN Newton collector direction",
            )?,
        ])
    }
}

#[derive(Default)]
struct Counts {
    iterations: usize,
    backtracks: usize,
    evaluations: usize,
}

fn solve(t: &Topology<'_>, d: &Device, label: &str) -> Result<(Trial, Counts)> {
    domain_check(t, d, label)?;
    let mut p = electrical(t, d, [0.; 2])?.ok_or_else(|| {
        format!("P_BJT_RESIDUAL {label}: uncertified zero-voltage starting point")
    })?;
    let mut counts = Counts {
        evaluations: 1,
        ..Counts::default()
    };
    while !p.converged() {
        if counts.iterations == d.budget {
            return Err(format!(
                "P_BJT_CONVERGENCE {label}: Newton iteration budget {} exhausted before raw external KCL converged",
                d.budget
            ));
        }
        let delta = p.direction(t, d, label)?;
        let mut accepted = None;
        let mut damping = 1.;
        for _ in 0..TRIALS {
            let raw = [p.raw[0] + damping * delta[0], p.raw[1] + damping * delta[1]];
            if let Some(next) = electrical(t, d, raw)? {
                counts.evaluations += 1;
                if next.converged() || next.merit < p.merit {
                    accepted = Some(next);
                    break;
                }
            }
            counts.backtracks += 1;
            damping *= 0.5;
        }
        p = accepted.ok_or_else(|| {
            format!("P_BJT_CONVERGENCE {label}: no improving bounded Newton proposal")
        })?;
        counts.iterations += 1;
    }
    Ok((p, counts))
}

struct BranchPoint<'a> {
    id: &'a str,
    from: &'a str,
    to: &'a str,
    v: f64,
    i: f64,
    p: f64,
}

struct Physical<'a> {
    nodes: BTreeMap<&'a str, f64>,
    branches: Vec<BranchPoint<'a>>,
    pin_power: [f64; 3],
    delivered: f64,
    resistor: f64,
    bjt: f64,
    max_kcl: f64,
    max_power: f64,
}

fn add(sum: &mut f64, v: f64, quantity: &str) -> Result<()> {
    *sum = finite(*sum + v, quantity)?;
    Ok(())
}

fn scatter<'a>(kcl: &mut BTreeMap<&'a str, (f64, f64)>, n: &'a str, i: f64) -> Result<()> {
    let (s, a) = kcl
        .get_mut(n)
        .ok_or("P_BJT_RESIDUAL missing physical KCL node")?;
    add(s, i, "NPN signed KCL")?;
    add(a, i.abs(), "NPN KCL scale")
}

fn original<'a>(
    model: &'a Physics,
    t: &Topology<'a>,
    d: &'a Device,
    label: &str,
    p: &Trial,
) -> Result<Physical<'a>> {
    let [vb, vc] = p.raw;
    let nodes = BTreeMap::from([
        (t.base.pin, vb),
        (t.collector.pin, vc),
        (t.base.rail, t.base.bias),
        (t.collector.rail, t.collector.bias),
        (t.ground, 0.),
    ]);
    let voltage = |n: &str| {
        nodes
            .get(n)
            .copied()
            .ok_or_else(|| format!("P_BJT_RESIDUAL {label}: missing landed potential at {n}"))
    };
    let mut kcl = nodes
        .keys()
        .map(|&n| (n, (0., 0.)))
        .collect::<BTreeMap<_, _>>();
    let mut branches = Vec::new();
    let (mut delivered, mut resistor, mut sum_p, mut power_scale) = (0., 0., 0., 0.);
    for (id, b) in &model.branches {
        let raw = finite(
            voltage(&b.from)? - voltage(&b.to)?,
            "NPN original terminal difference",
        )?;
        let current = match b.device {
            Element::R(r) => {
                let i = finite(raw / r, "NPN physical resistor current")?;
                if i == 0. && raw != 0. {
                    return Err(format!(
                        "P_BJT_RESIDUAL {label}: original resistor current underflows at {id}"
                    ));
                }
                add(
                    &mut resistor,
                    mul(mul(r, i, "NPN resistor RI")?, i, "NPN resistor RI^2")?,
                    "NPN total resistor dissipation",
                )?;
                i
            }
            Element::V(target) => {
                if exceeded(raw - target, raw.abs() + target.abs(), 2e-15, 64.) {
                    return Err(format!(
                        "P_BJT_RESIDUAL {label}: original fixed voltage mismatch at {id}"
                    ));
                }
                let f = [t.base, t.collector].into_iter().find(|f| f.source == id).ok_or_else(||
                    format!("P_BJT_RESIDUAL {label}: physical voltage source has no authored feed at {id}"))?;
                // Each distinct rail has exactly one resistor and its own
                // ideal source. Source current comes from its real rail KCL.
                let out = finite(
                    (voltage(f.rail)? - voltage(f.pin)?) / f.resistance,
                    "NPN fixed rail current",
                )?;
                if b.from == f.rail { -out } else { out }
            }
            _ => return Err(format!("P_BJT_TOPOLOGY {id}: {MIXED}")),
        };
        let watts = mul(raw, current, "NPN oriented branch power")?;
        if matches!(b.device, Element::V(_)) {
            add(&mut delivered, -watts, "NPN signed source delivery")?;
        }
        scatter(&mut kcl, &b.from, current)?;
        scatter(&mut kcl, &b.to, -current)?;
        add(&mut sum_p, watts, "NPN physical power sum")?;
        add(&mut power_scale, watts.abs(), "NPN physical power scale")?;
        branches.push(BranchPoint {
            id,
            from: &b.from,
            to: &b.to,
            v: raw,
            i: current,
            p: watts,
        });
    }
    let mut pin_power = [0.; 3];
    let (mut bjt, mut pin_scale, mut pin_sum) = (0., 0., 0.);
    for ((n, &amp), watts) in d.ends.iter().zip(&p.pins).zip(&mut pin_power) {
        *watts = mul(voltage(n)?, amp, "NPN physical pin power")?;
        scatter(&mut kcl, n, amp)?;
        add(&mut pin_sum, amp, "NPN signed pin current sum")?;
        add(&mut pin_scale, amp.abs(), "NPN signed pin current scale")?;
        add(&mut bjt, *watts, "NPN total pin power")?;
        add(&mut sum_p, *watts, "NPN physical power sum")?;
        add(&mut power_scale, watts.abs(), "NPN physical power scale")?;
    }
    if exceeded(pin_sum, pin_scale, 2e-14, 128.) {
        return Err(format!(
            "P_BJT_RESIDUAL {label}: independently reconstructed pin currents do not close"
        ));
    }
    let mut max_kcl = 0_f64;
    for (n, (sum, scale)) in kcl {
        if exceeded(sum, scale, 2e-14, 128.) {
            return Err(format!(
                "P_BJT_RESIDUAL {label}: original KCL does not close at {n}"
            ));
        }
        max_kcl = max_kcl.max(sum.abs());
    }
    let [be, bc] = p.junction;
    let [ifwd, irev] = p.transport;
    // F/R are each monotone in their own bias. Each of these terms in
    // the reciprocal device dissipation identity is nonnegative in exact
    // arithmetic; compare to raw pin power without using it as output.
    let terms = [
        mul(ifwd - irev, be - bc, "NPN transport dissipation witness")?,
        mul(
            mul(
                1. / d.alpha[0] - 1.,
                ifwd,
                "NPN forward witness coefficient",
            )?,
            be,
            "NPN forward junction dissipation witness",
        )?,
        mul(
            mul(
                1. / d.alpha[1] - 1.,
                irev,
                "NPN reverse witness coefficient",
            )?,
            bc,
            "NPN reverse junction dissipation witness",
        )?,
    ];
    let intrinsic = finite(terms.iter().sum(), "NPN independent device power")?;
    let physical = finite(delivered - resistor - bjt, "NPN signed power defect")?;
    if exceeded(bjt - intrinsic, power_scale + intrinsic.abs(), 2e-13, 128.)
        || (bjt < 0. && exceeded(bjt, power_scale, 2e-13, 128.))
        || exceeded(physical, power_scale, 2e-13, 128.)
        || exceeded(sum_p, power_scale, 2e-13, 128.)
    {
        return Err(format!(
            "P_BJT_RESIDUAL {label}: original signed power and reciprocal device work do not close"
        ));
    }
    Ok(Physical {
        nodes,
        branches,
        pin_power,
        delivered,
        resistor,
        bjt,
        max_kcl,
        max_power: physical.abs().max(sum_p.abs()),
    })
}

fn region([be, bc]: [f64; 2]) -> &'static str {
    if be == 0. || bc == 0. {
        return "junction_boundary";
    }
    match (be > 0., bc > 0.) {
        (true, false) => "forward_active",
        (false, true) => "reverse_active",
        (true, true) => "saturation",
        (false, false) => "cutoff",
    }
}

fn append(
    text: &mut String,
    time: f64,
    label: &str,
    dev: &Device,
    p: &Trial,
    point: &Physical<'_>,
) -> Result<()> {
    for (&n, &v) in &point.nodes {
        let _ = writeln!(text, "{time},node,{n},,,,{v:.17e},,");
    }
    for b in &point.branches {
        let _ = writeln!(
            text,
            "{time},branch,{},,{},{},{:.17e},{:.17e},{:.17e}",
            b.id, b.from, b.to, b.v, b.i, b.p
        );
    }
    for (idx, kind) in PIN.into_iter().enumerate() {
        let node = dev.ends[idx].as_str();
        let _ = writeln!(
            text,
            "{time},pin,{label},{kind},{node},,{:.17e},{:.17e},{:.17e}",
            point.nodes[node], p.pins[idx], point.pin_power[idx]
        );
    }
    if text.len() > AUDIT_BYTES {
        return Err("P_LIMIT electrical audit byte budget exceeded".into());
    }
    Ok(())
}

fn device_json(label: &str, dev: &Device, p: &Trial, point: &Physical<'_>) -> String {
    let pins = PIN
        .into_iter()
        .enumerate()
        .map(|(idx, kind)| {
            let n = dev.ends[idx].as_str();
            format!(
                r#"{}:{{"node":{},"voltage_v":{:.17e},"current_a":{:.17e},"power_w":{:.17e}}}"#,
                quote(kind),
                quote(n),
                point.nodes[n],
                p.pins[idx],
                point.pin_power[idx]
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let [c, b, e] = &dev.ends;
    format!(
        concat!(
            r#"{}:{{"kind":"ebers_moll_npn","collector":{},"base":{},"emitter":{},"saturation_current_a":{:.17e},"voltage_scale_v":{:.17e},"#,
            r#""alpha_forward":{:.17e},"alpha_reverse":{:.17e},"operating_region":"{}","v_be_v":{:.17e},"v_bc_v":{:.17e},"terminals":{{{}}}}}"#
        ),
        quote(label),
        quote(c),
        quote(b),
        quote(e),
        dev.saturation,
        dev.scale,
        dev.alpha[0],
        dev.alpha[1],
        region(p.junction),
        p.junction[0],
        p.junction[1],
        pins
    )
}

pub(super) fn run(model: &Physics, label: &str, dev: &Device) -> Result<PhysicsRun> {
    let t = topology(model, label, dev)?;
    let (step, end) = model.timing.ok_or("P_TIME missing time declaration")?;
    let times = grid(step, end)?;
    let per = model.nodes.len() + 1 + model.branches.len() + PIN.len();
    if times.len().saturating_mul(per) > AUDIT_ROWS {
        return Err("P_LIMIT electrical audit row budget exceeded".into());
    }
    let (p, counts) = solve(&t, dev, label)?;
    let point = original(model, &t, dev, label, &p)?;
    let mut traces = [
        ("P_source_delivered", "W"),
        ("P_resistor", "W"),
        ("P_bjt", "W"),
        ("P_balance", "W"),
        ("E_source_delivered", "J"),
        ("E_resistor", "J"),
        ("E_bjt", "J"),
        ("E_balance", "J"),
    ]
    .map(|(name, unit)| Trace {
        name: name.into(),
        unit: unit.into(),
        values: Vec::with_capacity(times.len()),
    });
    let mut audit =
        String::from("time_s,kind,label,terminal,from,to,voltage_V,current_A,power_W\n");
    let mut max_energy = 0_f64;
    let mut last = [0.; 3];
    let power = finite(
        point.delivered - point.resistor - point.bjt,
        "NPN signed power balance",
    )?;
    for &time in &times {
        last = [
            mul(time, point.delivered, "NPN signed source energy")?,
            mul(time, point.resistor, "NPN resistor energy")?,
            mul(time, point.bjt, "NPN device energy")?,
        ];
        let defect = finite(last[0] - last[1] - last[2], "NPN signed energy difference")?;
        if exceeded(defect, last.iter().map(|v| v.abs()).sum(), 2e-13, 128.) {
            return Err(format!(
                "P_BJT_RESIDUAL {label}: original signed energy does not close"
            ));
        }
        max_energy = max_energy.max(defect.abs());
        for (tr, value) in traces.iter_mut().zip([
            point.delivered,
            point.resistor,
            point.bjt,
            power,
            last[0],
            last[1],
            last[2],
            defect,
        ]) {
            tr.values.push(value);
        }
        append(&mut audit, time, label, dev, &p, &point)?;
    }
    let nodes = point
        .nodes
        .iter()
        .map(|(n, v)| format!("{}:{v:.17e}", quote(n)))
        .collect::<Vec<_>>()
        .join(",");
    let branches = point
        .branches
        .iter()
        .map(|r| {
            format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{:.17e},"current_a":{:.17e},"power_w":{:.17e}}}"#,
                quote(r.id),
                quote(r.from),
                quote(r.to),
                r.v,
                r.i,
                r.p
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let residual = p.residual[0].abs().max(p.residual[1].abs());
    let json = format!(
        concat!(
            r#"{{"schema":1,"format":"ruat-physics 1","variant":"nonlinear_bjt_npn_dc","status":"unchecked","samples":{},"#,
            r#""capacitor":null,"inductor":null,"initial_energy_j":0,"source_delivered_power_w":{:.17e},"resistor_power_w":{:.17e},"bjt_power_w":{:.17e},"#,
            r#""max_kcl_a":{:.17e},"max_abs_power_balance_w":{:.17e},"max_abs_energy_defect_j":{:.17e},"#,
            r#""final_source_energy_j":{:.17e},"final_resistor_energy_j":{:.17e},"final_bjt_energy_j":{:.17e},"#,
            r#""final_voltages_v":{{{}}},"final_branches":{{{}}},"bjts":{{{}}},"#,
            r#""solver":{{"kind":"damped_newton_ebers_moll_npn","max_iterations":{},"iterations":{},"backtracks":{},"trial_evaluations":{},"max_abs_load_line_residual_v":{:.17e}}}}}"#
        ),
        times.len(),
        point.delivered,
        point.resistor,
        point.bjt,
        point.max_kcl,
        point.max_power,
        max_energy,
        last[0],
        last[1],
        last[2],
        nodes,
        branches,
        device_json(label, dev, &p, &point),
        dev.budget,
        counts.iterations,
        counts.backtracks,
        counts.evaluations,
        residual
    );
    Ok(PhysicsRun {
        waves: Waveforms::new(times, traces.into())?,
        audit,
        json,
    })
}
