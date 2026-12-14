use super::*;
use crate::{Trace, ode::Stepper, report::quote};
use std::cell::Cell;

#[derive(Debug)]
pub struct Event {
    pub id: String,
    pub time: f64,
    pub before: f64,
    pub after: f64,
}
#[derive(Debug)]
pub struct GraphRun {
    pub waves: Waveforms,
    pub ticks: BTreeMap<String, Vec<f64>>,
    pub accepted: usize,
    pub rejected: usize,
    pub events: Vec<Event>,
    pub solver: Solver,
}
impl GraphRun {
    pub fn json(&self) -> String {
        let values = self
            .waves
            .channels()
            .iter()
            .map(|c| {
                format!(
                    r#"{{"name":{},"unit":{},"value":{}}}"#,
                    quote(&c.name),
                    quote(&c.unit),
                    c.values[c.values.len() - 1]
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let ticks = self
            .ticks
            .iter()
            .map(|(id, v)| format!("{}:{}", quote(id), v.len()))
            .collect::<Vec<_>>()
            .join(",");
        let events = self
            .events
            .iter()
            .map(|e| {
                format!(
                    r#"{{"event":{},"time_s":{},"before":{},"after":{}}}"#,
                    quote(&e.id),
                    e.time,
                    e.before,
                    e.after
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"schema":1,"format":"ruat-graph 1","status":"unchecked","solver":{},"samples":{},"accepted":{},"rejected":{},"ticks":{{{ticks}}},"events":[{events}],"final":[{values}]}}"#,
            quote(self.solver.name()),
            self.waves.time().len(),
            self.accepted,
            self.rejected
        )
    }
}

#[derive(Default, Clone, Copy)]
struct Memory {
    held: f64,
    pending: f64,
    pid: [f64; 2],
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 16. * f64::EPSILON * a.abs().max(b.abs())
}
fn due(t: f64, p: f64) -> bool {
    near(t, (t / p).round() * p)
}
fn pulse(t: f64, width: f64, per: f64, left: bool) -> bool {
    if due(t, per) {
        return !left;
    }
    let k = (t / per).floor();
    if near(t, k * per + width) {
        return left;
    }
    t < k * per + width
}
fn random(seed: u64, n: u64) -> f64 {
    // Counter-based SplitMix64: rejected steps never consume random numbers.
    let mut z = seed.wrapping_add(n.wrapping_add(1).wrapping_mul(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / 9007199254740992.
}
fn calendar(g: &Graph) -> Result<Vec<f64>> {
    let mut stamps = vec![g.end];
    let mut grids = vec![(0., g.dt)];
    for b in &g.blocks {
        if let Some(p) = b.desc.period {
            grids.push((0., p))
        }
        match b.op {
            Op::Step(t, _, _) if t > 0. && t < g.end => stamps.push(t),
            Op::Pulse(w, p, _, _) => {
                grids.push((0., p));
                grids.push((w, p));
            }
            _ => {}
        }
    }
    grids.dedup();
    for (start, per) in grids {
        for n in 0..=limits::SAMPLES {
            let t = n as f64 * per + start;
            if t > g.end {
                break;
            }
            if n == limits::SAMPLES || stamps.len() >= limits::SAMPLES * 8 {
                return Err("G_LIMIT calendar too large".into());
            }
            stamps.push(t);
        }
    }
    stamps.sort_by(f64::total_cmp);
    stamps.dedup_by(|a, b| near(*a, *b));
    if stamps.len() > limits::SAMPLES || stamps.len() > limits::MODEL_WORK / g.slots {
        return Err("G_LIMIT simulation budget exceeded".into());
    }
    for t in &mut stamps {
        let q = (*t / g.dt).round() * g.dt;
        if near(*t, g.end) {
            *t = g.end
        } else if near(*t, q) {
            *t = q
        }
    }
    Ok(stamps)
}

struct Context<'a> {
    graph: &'a Graph,
    mem: Vec<Memory>,
    work: Cell<usize>,
}
#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Sample,
    Continuous,
    Left,
}
impl Context<'_> {
    /// Pure with respect to signals and state. The evaluation budget counts
    /// successful and failed numerical probes, not just published samples.
    fn evaluate(&self, t: f64, x: &[f64], phase: Phase) -> Result<Vec<f64>> {
        let g = self.graph;
        self.work.set(
            self.work
                .get()
                .checked_sub(g.slots)
                .ok_or("G_LIMIT evaluation budget exhausted")?,
        );
        let mut y = vec![0.; g.slots];
        for &i in &g.order {
            let b = &g.blocks[i];
            let m = self.mem[i];
            let tick = phase == Phase::Sample && b.desc.period.is_none_or(|p| due(t, p));
            let left = phase == Phase::Left;
            let s = b.state;
            let a = |j: usize| y[b.inputs[j]];
            let run = || -> Result<f64> {
                use Op::*;
                if !tick && b.desc.period.is_some() {
                    return Ok(m.held);
                }
                let value = match &b.op {
                    Constant(c) => *c,
                    Step(at, lo, hi) => {
                        if (t > *at && !near(t, *at)) || (!left && near(t, *at)) {
                            *hi
                        } else {
                            *lo
                        }
                    }
                    Ramp(k, c) => k * t + c,
                    Sine(amp, hz, phi, c) => amp * (std::f64::consts::TAU * hz * t + phi).sin() + c,
                    Pulse(w, p, hi, lo) => {
                        if pulse(t, *w, *p, left) {
                            *hi
                        } else {
                            *lo
                        }
                    }
                    Random(seed, lo, hi) => {
                        let q = random(*seed, (t / b.desc.period.unwrap_or(1.)).round() as u64);
                        lo * (1. - q) + hi * q
                    }
                    Gain(k) => a(0) * k,
                    Sum(k) => k.iter().enumerate().map(|(j, v)| a(j) * v).sum(),
                    Product => a(0) * a(1),
                    Divide => {
                        if a(1) == 0. {
                            return Err("division by zero".into());
                        }
                        a(0) / a(1)
                    }
                    Abs => a(0).abs(),
                    Power(n) => a(0).powi(*n),
                    Integrator => x[s],
                    Derivative(tau) => (a(0) - x[s]) / tau,
                    Linear(sys) => {
                        sys.output(&x[s..s + sys.order()], if sys.direct() { a(0) } else { 0. })?
                    }
                    Delay | DiscreteIntegrator => m.held,
                    Hold | Sink => a(0),
                    Saturation(lo, hi) => a(0).clamp(*lo, *hi),
                    DeadZone(lo, hi) => a(0) - a(0).clamp(*lo, *hi),
                    Relay(lo, hi, off, on) => {
                        if !tick {
                            m.held
                        } else if a(0) >= *hi {
                            *on
                        } else if a(0) <= *lo {
                            *off
                        } else {
                            m.held
                        }
                    }
                    Rate(fall, rise) => {
                        if t == 0. {
                            m.held
                        } else {
                            let p = b.desc.period.unwrap_or_default();
                            a(0).clamp(m.held - fall * p, m.held + rise * p)
                        }
                    }
                    And => f64::from(a(0) != 0. && a(1) != 0.),
                    Or => f64::from(a(0) != 0. || a(1) != 0.),
                    Not => f64::from(a(0) == 0.),
                    Compare(op) => f64::from(match op.as_str() {
                        "lt" => a(0) < a(1),
                        "le" => a(0) <= a(1),
                        "gt" => a(0) > a(1),
                        "ge" => a(0) >= a(1),
                        "eq" => a(0) == a(1),
                        _ => a(0) != a(1),
                    }),
                    Switch => {
                        if a(0) != 0. {
                            a(1)
                        } else {
                            a(2)
                        }
                    }
                    Selector(idx) => y[b.inputs[0] + idx],
                    Mux | Demux => a(0),
                    Pid(pid) => pid.evaluate(a(0), [x[s], x[s + 1]])?.0,
                    SampledPid(pid) => {
                        pid.sample(a(0), m.pid, b.desc.period.unwrap_or_default())?
                            .0
                    }
                };
                if !value.is_finite() {
                    return Err("non-finite output".into());
                }
                Ok(value)
            };
            let value = run().map_err(|e| format!("G_EVAL {}.0 t={t}: {e}", b.desc.id))?;
            y[b.output] = value;
            match b.op {
                Op::Mux => {
                    for (j, &q) in b.inputs.iter().enumerate() {
                        y[b.output + j] = y[q];
                    }
                }
                Op::Demux => {
                    for j in 0..b.desc.outputs.len() {
                        y[b.output + j] = y[b.inputs[0] + j];
                    }
                }
                _ => {}
            }
        }
        Ok(y)
    }
    fn rhs(&self, t: f64, x: &[f64], edge: f64) -> Result<Vec<f64>> {
        let y = self.evaluate(
            t,
            x,
            if near(t, edge) {
                Phase::Left
            } else {
                Phase::Continuous
            },
        )?;
        let mut dx = vec![0.; x.len()];
        for b in &self.graph.blocks {
            let s = b.state;
            match &b.op {
                Op::Integrator => dx[s] = y[b.inputs[0]],
                Op::Derivative(_) => dx[s] = y[b.output],
                Op::Linear(sys) => dx[s..s + sys.order()].copy_from_slice(
                    &sys.derivative(&x[s..s + sys.order()], y[b.inputs[0]])
                        .map_err(|e| format!("{}: {e}", b.desc.id))?,
                ),
                Op::Pid(pid) => {
                    dx[s..s + 2].copy_from_slice(&pid.evaluate(y[b.inputs[0]], [x[s], x[s + 1]])?.1)
                }
                _ => {}
            }
        }
        Ok(dx)
    }

    /// Expose buffers from the previous local tick together. All writes
    /// below use the same snapshot, including cascaded holds and delays.
    fn sample(
        &mut self,
        t: f64,
        x: &[f64],
        ticks: &mut BTreeMap<String, Vec<f64>>,
    ) -> Result<(Vec<f64>, bool)> {
        let mut restart = false;
        for (b, m) in self.graph.blocks.iter().zip(&mut self.mem) {
            if matches!(b.op, Op::Delay | Op::DiscreteIntegrator)
                && b.desc.period.is_some_and(|p| due(t, p))
            {
                m.held = m.pending;
            }
        }
        let y = self.evaluate(t, x, Phase::Sample)?;
        for (b, m) in self.graph.blocks.iter().zip(&mut self.mem) {
            match b.op {
                Op::Relay(..) => {
                    restart |= m.held != y[b.output];
                    m.held = y[b.output];
                }
                Op::Step(at, ..) if near(t, at) => restart = true,
                Op::Pulse(w, p, ..) if pulse(t, w, p, true) != pulse(t, w, p, false) => {
                    restart = true
                }
                _ => {}
            }
            if let Some(p) = b.desc.period
                && due(t, p)
            {
                ticks.entry(b.desc.id.clone()).or_default().push(t);
                restart = true;
                let u = || y[b.inputs[0]];
                match b.op {
                    Op::Delay => m.pending = u(),
                    Op::DiscreteIntegrator => m.pending = m.held + p * u(),
                    Op::SampledPid(pid) => m.pid = pid.sample(u(), m.pid, p)?.1,
                    _ => {}
                }
                m.held = y[b.output];
                if !m.pending.is_finite() {
                    return Err(format!("G_EVAL {} non-finite update t={t}", b.desc.id));
                }
            }
        }
        Ok((y, restart))
    }
}

impl Guard {
    fn crossed(&self, lo: f64, hi: f64) -> bool {
        let b = self.threshold;
        // A cancellation such as -1 + RK4(1) may leave one ulp of
        // the starting state even when the threshold itself is zero.
        // Use the local scale, never a fixed floor for small signals.
        let fuzz = 8. * f64::EPSILON * lo.abs().max(hi.abs()).max(b.abs());
        if self.rising {
            lo < b && hi > lo && (hi >= b || b - hi <= fuzz)
        } else {
            lo > b && hi < lo && (hi <= b || hi - b <= fuzz)
        }
    }
}
struct Recording {
    times: Vec<f64>,
    channels: Vec<Trace>,
    ticks: BTreeMap<String, Vec<f64>>,
    events: Vec<Event>,
}
impl Recording {
    fn push(&mut self, g: &Graph, t: f64, y: &[f64]) -> Result<()> {
        if self.times.len() >= limits::SAMPLES {
            return Err("G_LIMIT too many event samples".into());
        }
        self.times.push(t);
        for (tr, &i) in self.channels.iter_mut().zip(&g.sinks) {
            let b = &g.blocks[i];
            tr.values.push(
                b.unit
                    .from_si(y[b.output])
                    .map_err(|e| format!("{} t={t}: {e}", b.desc.id))?,
            );
        }
        Ok(())
    }
}
impl Context<'_> {
    fn interval(
        &self,
        mut t: f64,
        edge: f64,
        x: &mut Vec<f64>,
        step: &mut Stepper,
        out: &mut Recording,
    ) -> Result<()> {
        let g = self.graph;
        let rhs = |t, x: &[f64]| self.rhs(t, x, edge);
        while t < edge && !x.is_empty() {
            let (end, y) = step.advance(g.method, t, edge, x, rhs)?;
            let trial = |h| {
                step.trial(g.method, t, h, x, rhs)
                    .map(|p| p.0)
                    .map_err(|e| format!("event probe t={t} h={h}: {e}"))
            };
            let mut roots = Vec::new();
            let mut first = end;
            for guard in &g.guards {
                let q = g.blocks[guard.block].state;
                if !guard.crossed(x[q], y[q]) {
                    continue;
                }
                let (mut a, mut b) = (t, end);
                for _ in 0..64 {
                    let m = a + (b - a) / 2.;
                    if m == a || m == b {
                        break;
                    }
                    if guard.crossed(x[q], trial(m - t)?[q]) {
                        b = m
                    } else {
                        a = m
                    }
                }
                if near(b, end) {
                    b = end
                }
                first = first.min(b);
                roots.push((b, guard));
            }
            if roots.is_empty() {
                step.commit(end - t, x);
                *x = y;
                t = end;
                continue;
            }
            if first <= t || out.events.len() + roots.len() > 4096 {
                return Err(format!("G_EVENT event limit t={t} h={}", end - t));
            }
            let mut z = if first == end { y } else { trial(first - t)? };
            // BTreeMap ID order for simultaneous events. Conflicting resets
            // are rejected rather than silently choosing a last writer.
            let mut reset = vec![false; z.len()];
            for (root, guard) in roots {
                if !near(first, root) {
                    continue;
                }
                let b = &g.blocks[guard.block];
                if reset[b.state] {
                    return Err(format!(
                        "G_EVENT conflicting resets {} t={first}",
                        b.desc.id
                    ));
                }
                reset[b.state] = true;
                out.events.push(Event {
                    id: guard.id.clone(),
                    time: first,
                    before: b.unit.from_si(z[b.state])?,
                    after: b.unit.from_si(guard.reset)?,
                });
                z[b.state] = guard.reset;
            }
            step.commit(first - t, x);
            step.restart();
            *x = z;
            t = first;
            if t < edge {
                out.push(g, t, &self.evaluate(t, x, Phase::Continuous)?)?;
            }
        }
        Ok(())
    }
}
impl Graph {
    pub fn run(&self) -> Result<GraphRun> {
        let calendar = calendar(self)?;
        let mut out = Recording {
            times: Vec::new(),
            events: Vec::new(),
            ticks: BTreeMap::new(),
            channels: self
                .sinks
                .iter()
                .map(|&i| {
                    let d = &self.blocks[i].desc;
                    Trace {
                        name: d.id.clone(),
                        unit: d.unit.clone(),
                        values: Vec::with_capacity(calendar.len()),
                    }
                })
                .collect(),
        };
        let mut ctx = Context {
            graph: self,
            work: Cell::new(limits::MODEL_WORK),
            mem: self
                .blocks
                .iter()
                .map(|b| {
                    let initial = b.desc.initial.first().copied().unwrap_or_default();
                    Memory {
                        held: initial,
                        pending: initial,
                        ..Default::default()
                    }
                })
                .collect(),
        };
        let mut x = self.states.clone();
        let mut t = 0.;
        let mut step = Stepper::default();
        for edge in calendar {
            ctx.interval(t, edge, &mut x, &mut step, &mut out)?;
            let (y, restart) = ctx.sample(edge, &x, &mut out.ticks)?;
            if restart {
                step.restart();
            }
            out.push(self, edge, &y)?;
            t = edge;
        }
        Ok(GraphRun {
            waves: Waveforms::new(out.times, out.channels)?,
            events: out.events,
            ticks: out.ticks,
            accepted: step.accepted,
            rejected: step.rejected,
            solver: self.method,
        })
    }
}
