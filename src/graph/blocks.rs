use super::*;

#[derive(Debug)]
pub(super) enum Op {
    Constant(f64),
    Step(f64, f64, f64),
    Ramp(f64, f64),
    Sine(f64, f64, f64, f64),
    Pulse(f64, f64, f64, f64),
    Random(u64, f64, f64),
    Gain(f64),
    Sum(Vec<f64>),
    Product,
    Divide,
    Abs,
    Power(i32),
    Integrator,
    Derivative(f64),
    Linear(StateSpace),
    Delay,
    Hold,
    DiscreteIntegrator,
    Saturation(f64, f64),
    DeadZone(f64, f64),
    Relay(f64, f64, f64, f64),
    Rate(f64, f64),
    And,
    Or,
    Not,
    Compare(String),
    Switch,
    Selector(usize),
    Mux,
    Demux,
    Pid(Pid),
    SampledPid(Pid),
    Sink,
}
impl Op {
    pub fn continuous(&self) -> bool {
        matches!(
            self,
            Self::Integrator | Self::Derivative(_) | Self::Linear(_) | Self::Pid(_)
        )
    }
}

fn positive(s: &str) -> Result<f64> {
    let x = number(s)?;
    if x <= 0. {
        return Err("must be positive".into());
    }
    Ok(x)
}
fn vector(s: &str) -> Result<Vec<f64>> {
    s.split(',').map(number).collect()
}
fn width(s: &str) -> Result<usize> {
    s.parse::<usize>()
        .ok()
        .filter(|w| (2..=WIDTH).contains(w))
        .ok_or("expected width 2..16".into())
}
fn linear(u: &str) -> Result<Port> {
    let p = Port::real(u)?;
    if p.kind == Kind::AbsoluteTemperature {
        return Err("affine units require an explicit difference".into());
    }
    Ok(p)
}
fn bounds(a: f64, b: f64) -> Result<(f64, f64)> {
    if a >= b {
        return Err("lower bound must precede upper".into());
    }
    Ok((a, b))
}

impl Block {
    pub(super) fn new(id: &str, k: &str, u: &str, args: &[&str]) -> Result<Self> {
        use Op::*;
        let unit = Unit::parse(u)?;
        let p = Port::real(u)?;
        let val = |s: &str| unit.to_si(number(s)?);
        let scaled = |s: &str| {
            let x = number(s)? * unit.scale();
            if !x.is_finite() {
                return Err("non-finite scaled input".to_string());
            }
            Ok(x)
        };
        let mut initial = vec![];
        let mut period = None;
        let mut outputs = vec![p];
        let logic = Port::logic();
        if unit.affine()
            && !matches!(
                k,
                "constant"
                    | "step"
                    | "ramp"
                    | "scope"
                    | "display"
                    | "log"
                    | "saturation"
                    | "delay"
                    | "hold"
                    | "switch"
            )
        {
            return Err(
                "absolute temperature is not a linear quantity; use K for differences".into(),
            );
        }
        let (op, inputs) = match (k, args) {
            ("constant", [v]) => (Constant(val(v)?), vec![]),
            ("step", [t, a, b]) => (Step(number(t)?, val(a)?, val(b)?), vec![]),
            ("ramp", [s, b]) => (Ramp(scaled(s)?, val(b)?), vec![]),
            ("sine", [amp, hz, phase, bias]) => (
                Sine(scaled(amp)?, positive(hz)?, number(phase)?, val(bias)?),
                vec![],
            ),
            ("pulse", [t, per, on, off]) => {
                let per = positive(per)?;
                let t = positive(t)?;
                if t >= per {
                    return Err("pulse needs 0 < width < period".into());
                }
                (Pulse(t, per, val(on)?, val(off)?), vec![])
            }
            ("random", [per, seed, lo, hi]) => {
                period = Some(positive(per)?);
                let (lo, hi) = bounds(val(lo)?, val(hi)?)?;
                (
                    Random(seed.parse().map_err(|_| "invalid seed")?, lo, hi),
                    vec![],
                )
            }
            ("gain", [v]) => (Gain(number(v)?), vec![p]),
            ("gain", [v, g, rest @ ..]) if rest.len() <= 1 => {
                let gain = Unit::parse(g)?;
                if gain.affine() {
                    return Err("affine gain".into());
                }
                let d = p.dimension.combine(gain.dimension, b'/')?;
                let src = if let Some(u) = rest.first() {
                    linear(u)?
                } else if gain.dimension == ONE {
                    p
                } else {
                    Port::derived(d)
                };
                if src.dimension != d {
                    return Err("G_TYPE incompatible gain unit".into());
                }
                (Gain(gain.to_si(number(v)?)?), vec![src])
            }
            ("sum", [signs])
                if !signs.is_empty()
                    && signs.len() <= WIDTH
                    && signs.bytes().all(|c| matches!(c, b'+' | b'-')) =>
            {
                (
                    Sum(signs
                        .bytes()
                        .map(|c| if c == b'+' { 1. } else { -1. })
                        .collect()),
                    vec![p; signs.len()],
                )
            }
            ("difference", [src]) => {
                let q = Port::real(src)?;
                if q.kind != Kind::AbsoluteTemperature || p.dimension != q.dimension {
                    return Err("G_TYPE expected temperature difference".into());
                }
                (Sum(vec![1., -1.]), vec![q, q])
            }
            ("product" | "divide", [a, b]) => {
                let (a, b) = (linear(a)?, linear(b)?);
                let div = k == "divide";
                if a.dimension
                    .combine(b.dimension, if div { b'/' } else { b'*' })?
                    != p.dimension
                {
                    return Err("G_TYPE incompatible product unit".into());
                }
                (if div { Divide } else { Product }, vec![a, b])
            }
            ("abs", []) => (Abs, vec![p]),
            ("power", [src, exp]) => {
                let src = linear(src)?;
                let n = exp
                    .parse::<i32>()
                    .ok()
                    .filter(|n| (-16..=16).contains(n))
                    .ok_or("expected integer exponent -16..16")?;
                let mut d = ONE;
                for _ in 0..n.abs() {
                    d = d.combine(src.dimension, if n < 0 { b'/' } else { b'*' })?;
                }
                if d != p.dimension {
                    return Err("G_TYPE incompatible power unit".into());
                }
                (Power(n), vec![src])
            }
            ("integrator", [x]) | ("discrete_integrator", [_, x]) => {
                initial.push(val(x)?);
                let input = if p.kind == Kind::Angle {
                    Port::real("rad/s")?
                } else {
                    Port::derived(p.dimension.combine(SECOND, b'/')?)
                };
                let op = if k == "integrator" {
                    Integrator
                } else {
                    period = Some(positive(args[0])?);
                    DiscreteIntegrator
                };
                (op, vec![input])
            }
            ("derivative", [tau]) => {
                initial.push(0.);
                let input = if p.kind == Kind::AngularSpeed {
                    Port::real("rad")?
                } else {
                    Port::derived(p.dimension.combine(SECOND, b'*')?)
                };
                (Derivative(positive(tau)?), vec![input])
            }
            ("transfer", [src, num, den]) => {
                let sys = Transfer::new(vector(num)?, vector(den)?)?.state_space()?;
                initial = vec![0.; sys.order()];
                (Linear(sys), vec![linear(src)?])
            }
            ("state_space", [src, a, b, c, d, x]) => {
                let sys = StateSpace::new(vector(a)?, vector(b)?, vector(c)?, number(d)?)?;
                initial = vector(x)?;
                if initial.len() != sys.order() {
                    return Err("wrong initial state dimension".into());
                }
                (Linear(sys), vec![linear(src)?])
            }
            ("delay", [per, v]) => {
                initial.push(val(v)?);
                period = Some(positive(per)?);
                (Delay, vec![p])
            }
            ("hold", [per]) => {
                period = Some(positive(per)?);
                (Hold, vec![p])
            }
            ("saturation" | "dead_zone", [lo, hi]) => {
                let (lo, hi) = bounds(val(lo)?, val(hi)?)?;
                (
                    if k == "saturation" {
                        Saturation(lo, hi)
                    } else {
                        DeadZone(lo, hi)
                    },
                    vec![p],
                )
            }
            ("relay", [lo, hi, off, on]) => {
                let (lo, hi) = bounds(val(lo)?, val(hi)?)?;
                initial.push(val(off)?);
                (Relay(lo, hi, val(off)?, val(on)?), vec![p])
            }
            ("rate_limit", [per, fall, rise, x]) => {
                period = Some(positive(per)?);
                initial.push(val(x)?);
                let (fall, rise) = (scaled(fall)?, scaled(rise)?);
                if fall <= 0. || rise <= 0. {
                    return Err("rates must be positive".into());
                }
                (Rate(fall, rise), vec![p])
            }
            ("compare", [src, op])
                if u == "1" && matches!(*op, "lt" | "le" | "eq" | "ne" | "ge" | "gt") =>
            {
                outputs[0] = logic;
                (Compare(op.to_string()), vec![Port::real(src)?; 2])
            }
            ("and" | "or" | "not", []) if u == "1" => {
                outputs[0] = logic;
                (
                    match k {
                        "and" => And,
                        "or" => Or,
                        _ => Not,
                    },
                    vec![logic; if k == "not" { 1 } else { 2 }],
                )
            }
            ("switch", []) => (Switch, vec![logic, p, p]),
            ("mux", [w]) => {
                let w = width(w)?;
                outputs[0].width = w;
                (Mux, vec![p; w])
            }
            ("demux", [w]) => {
                let w = width(w)?;
                outputs = vec![p; w];
                (Demux, vec![Port { width: w, ..p }])
            }
            ("selector", [w, i]) => {
                let width = width(w)?;
                let i = i
                    .parse()
                    .ok()
                    .filter(|i: &usize| *i < width)
                    .ok_or("selector index out of bounds")?;
                (Selector(i), vec![Port { width, ..p }])
            }
            ("pid", [src, kp, ki, kd, tau, lo, hi])
            | ("sampled_pid", [_, src, kp, ki, kd, tau, lo, hi]) => {
                let pid = crate::control::Pid::new(
                    number(kp)?,
                    number(ki)?,
                    number(kd)?,
                    number(tau)?,
                    val(lo)?,
                    val(hi)?,
                )?;
                initial = vec![0.; 2];
                let op = if k == "pid" {
                    Pid(pid)
                } else {
                    period = Some(positive(args[0])?);
                    SampledPid(pid)
                };
                (op, vec![linear(src)?])
            }
            ("scope" | "display" | "log", []) => {
                outputs.clear();
                (Sink, vec![p])
            }
            _ => return Err(format!("invalid {k} configuration")),
        };
        let direct = match &op {
            Integrator | Delay | DiscreteIntegrator => false,
            Linear(sys) => sys.direct(),
            _ => !inputs.is_empty(),
        };
        let wires = vec![0; inputs.len()];
        Ok(Self {
            desc: Description {
                id: id.into(),
                kind: k.into(),
                unit: u.into(),
                args: args.iter().map(|s| s.to_string()).collect(),
                inputs,
                outputs,
                direct,
                period,
                initial,
            },
            op,
            unit,
            output: 0,
            state: 0,
            inputs: wires,
        })
    }
}
