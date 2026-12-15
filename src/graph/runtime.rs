use super::*;
use crate::{
    Trace,
    ode::{Stepper, Trial, TrialError, TrialStep},
    report::quote,
};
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
    a.is_finite() && b.is_finite() && (a - b).abs() <= 16. * f64::EPSILON * a.abs().max(b.abs())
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
    grids.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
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
    for t in &mut stamps {
        let q = (*t / g.dt).round() * g.dt;
        if near(*t, g.end) {
            *t = g.end
        } else if near(*t, q) {
            *t = q
        }
    }
    // Canonicalize before merging: otherwise two distinct stamps may
    // independently snap to the same base point and fire its tasks twice.
    stamps.sort_by(f64::total_cmp);
    stamps.dedup_by(|a, b| near(*a, *b));
    if stamps.last().is_some_and(|&t| near(t, g.end)) {
        *stamps.last_mut().expect("calendar includes END") = g.end;
    }
    if stamps.len() > limits::SAMPLES || stamps.len() > limits::MODEL_WORK / g.slots {
        return Err("G_LIMIT simulation budget exceeded".into());
    }
    Ok(stamps)
}

/// Reverse traversal through direct port dependencies only; state outputs
/// do not pass changes through until an actual state update.
fn rhs_dependencies(g: &Graph) -> Vec<bool> {
    let mut used = vec![false; g.slots];
    for b in &g.blocks {
        match &b.op {
            Op::Integrator | Op::Derivative(_) | Op::Pid(_) => used[b.inputs[0]] = true,
            Op::Linear(sys) if sys.order() != 0 => used[b.inputs[0]] = true,
            _ => {}
        }
    }
    for &i in g.order.iter().rev() {
        let b = &g.blocks[i];
        // A sampled output is a memory barrier during continuous
        // evaluation; only its observable held update can change the RHS.
        if b.desc.period.is_some() || matches!(b.op, Op::Relay(..)) {
            continue;
        }
        match b.op {
            Op::Mux => {
                for (j, &q) in b.inputs.iter().enumerate() {
                    used[q] |= used[b.output + j];
                }
            }
            Op::Demux => {
                for j in 0..b.desc.outputs.len() {
                    used[b.inputs[0] + j] |= used[b.output + j];
                }
            }
            Op::Selector(j) => used[b.inputs[0] + j] |= used[b.output],
            _ if b.desc.direct && used[b.output] => {
                for &q in &b.inputs {
                    used[q] = true;
                }
            }
            _ => {}
        }
    }
    used
}

struct Context<'a> {
    graph: &'a Graph,
    mem: &'a mut [Memory],
    work: &'a Cell<usize>,
    rhs_uses: &'a [bool],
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
    fn evaluate(&self, t: f64, x: &[f64], phase: Phase) -> Trial<Vec<f64>> {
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
                Ok(value)
            };
            let value = run().map_err(|e| format!("G_EVAL {}.0 t={t}: {e}", b.desc.id))?;
            if !value.is_finite() {
                return Err(TrialError::Numeric(format!(
                    "G_EVAL {}.0 t={t}: non-finite output",
                    b.desc.id
                )));
            }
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
    fn rhs(&self, t: f64, x: &[f64], edge: f64) -> Trial<Vec<f64>> {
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
        for (b, m) in self.graph.blocks.iter().zip(self.mem.iter_mut()) {
            if matches!(b.op, Op::Delay | Op::DiscreteIntegrator)
                && b.desc.period.is_some_and(|p| due(t, p))
            {
                restart |= self.rhs_uses[b.output] && m.held != m.pending;
                m.held = m.pending;
            }
        }
        let y = self.evaluate(t, x, Phase::Sample)?;
        for (b, m) in self.graph.blocks.iter().zip(self.mem.iter_mut()) {
            match b.op {
                Op::Relay(..) => {
                    restart |= self.rhs_uses[b.output] && m.held != y[b.output];
                    m.held = y[b.output];
                }
                Op::Step(at, lo, hi) if near(t, at) && lo != hi => {
                    restart |= self.rhs_uses[b.output]
                }
                Op::Pulse(w, p, hi, lo)
                    if hi != lo && pulse(t, w, p, true) != pulse(t, w, p, false) =>
                {
                    restart |= self.rhs_uses[b.output];
                }
                _ => {}
            }
            if let Some(p) = b.desc.period
                && due(t, p)
            {
                ticks.entry(b.desc.id.clone()).or_default().push(t);
                restart |= self.rhs_uses[b.output] && m.held != y[b.output];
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
    fn crossed(&self, lo: (f64, f64), hi: (f64, f64)) -> bool {
        let b = self.threshold;
        // Compare compensated states, not a distance from the threshold.
        let below = |(x, d): (f64, f64)| x < b || (x == b && d < 0.);
        let above = |(x, d): (f64, f64)| x > b || (x == b && d > 0.);
        if self.rising {
            below(lo) && !below(hi)
        } else {
            above(lo) && !above(hi)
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
    ) -> Result<Option<f64>> {
        let g = self.graph;
        let rhs = |t, x: &[f64]| self.rhs(t, x, edge);
        let mut bound = edge;
        'advance: while t < edge && !x.is_empty() {
            let (end, y) = step.advance(g.method, t, bound, x, rhs)?;
            let trial = |probe: f64| -> Result<std::result::Result<TrialStep, String>> {
                if g.method == Solver::Bdf2 {
                    // A BDF2 step may use BE below a step-ratio cutoff.
                    // Root-find on one continuous interpolant of the
                    // accepted endpoints instead of switching formulas.
                    let f = (probe - t) / (end - t);
                    let state = x
                        .iter()
                        .zip(&y.state)
                        .map(|(a, b)| (1. - f) * a + f * b)
                        .collect();
                    return Ok(Ok(TrialStep {
                        state,
                        low: vec![0.; x.len()],
                        error: 0.,
                    }));
                }
                let estimate = step.trial(g.method, t, probe, x, rhs);
                match estimate {
                    Ok(z) if !z.error.is_finite() || z.error > 1. => {
                        Ok(Err(format!("embedded error={}", z.error)))
                    }
                    Ok(z) => Ok(Ok(z)),
                    Err(e) if e.retryable() && matches!(g.method, Solver::Rk45 { .. }) => {
                        Ok(Err(e.into()))
                    }
                    Err(e) => Err(format!(
                        "event probe t={t} h={}: {}",
                        probe - t,
                        String::from(e)
                    )),
                }
            };
            let mut roots = Vec::new();
            let mut first = end;
            for guard in &g.guards {
                let q = g.blocks[guard.block].state;
                let start = (x[q], step.low(q));
                if !guard.crossed(start, (y.state[q], y.low[q])) {
                    continue;
                }
                let (mut a, mut b) = (t, end);
                for _ in 0..64 {
                    let m = a + (b - a) / 2.;
                    if m == a || m == b {
                        break;
                    }
                    let mid = match trial(m)? {
                        Ok(y) => y,
                        Err(reason) => {
                            bound = step.retry_half(g.method, t, end, "event probe", &reason)?;
                            continue 'advance;
                        }
                    };
                    if guard.crossed(start, (mid.state[q], mid.low[q])) {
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
                step.commit(end - t, x, y.low);
                *x = y.state;
                t = end;
                bound = edge;
                continue;
            }
            if first <= t || out.events.len() + roots.len() > 4096 {
                return Err(format!("G_EVENT event limit t={t} h={}", end - t));
            }
            let mut z = if first == end {
                y
            } else {
                match trial(first)? {
                    Ok(y) => y,
                    Err(reason) => {
                        bound = step.retry_half(g.method, t, end, "event probe", &reason)?;
                        continue 'advance;
                    }
                }
            };
            // BTreeMap ID order for simultaneous events. Conflicting resets
            // are rejected rather than silently choosing a last writer.
            let mut reset = vec![false; z.state.len()];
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
                    before: b.unit.from_si(z.state[b.state])?,
                    after: b.unit.from_si(guard.reset)?,
                });
                z.state[b.state] = guard.reset;
                z.low[b.state] = 0.;
            }
            step.commit(first - t, x, z.low);
            step.restart();
            *x = z.state;
            if first < edge {
                // Stop only after committing the interior event. Resuming
                // uses the same calendar edge, stepper and held memory.
                out.push(g, first, &self.evaluate(first, x, Phase::Continuous)?)?;
                return Ok(Some(first));
            }
            // Let the same-time discrete calendar sample publish the
            // reset exactly once, after its usual sample-phase updates.
            break;
        }
        Ok(None)
    }
}
/// Reason an observable boundary became available. Event resets exactly
/// coincident with a calendar stamp appear at that single calendar boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundaryKind {
    Calendar,
    Event,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObservableBoundary {
    pub index: usize,
    pub time: f64,
    pub kind: BoundaryKind,
    pub events: usize,
    pub accepted_steps: usize,
    pub rejected_steps: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionStatus {
    Paused,
    Running,
    Finished,
    Failed,
}

/// The recorded slice of a scope signal, in the block's display unit.
#[derive(Clone, Copy, Debug)]
pub struct SessionChannel<'a> {
    pub name: &'a str,
    pub unit: &'a str,
    pub values: &'a [f64],
}

/// A graph and its running numerical state. Pausing stops only at an
/// observable boundary, not in the middle of an integrator or root search.
/// The first step exposes t=0; subsequent steps can be base-grid stamps,
/// asynchronous task/step edges or localized threshold events.
pub struct GraphSession {
    graph: Graph,
    execution: Execution,
    status: SessionStatus,
    failure: Option<String>,
}

impl GraphSession {
    pub fn new(graph: Graph) -> Result<Self> {
        let execution = Execution::new(&graph)?;
        Ok(Self {
            graph,
            execution,
            status: SessionStatus::Paused,
            failure: None,
        })
    }

    pub fn status(&self) -> SessionStatus {
        self.status
    }

    pub fn solver(&self) -> Solver {
        self.graph.method
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn latest(&self) -> Option<ObservableBoundary> {
        self.execution.latest
    }

    /// Unused engine work units. Reading or pausing never consumes work.
    pub fn remaining_work(&self) -> usize {
        self.execution.work.get()
    }

    pub fn times(&self) -> &[f64] {
        let count = self.latest().map_or(0, |b| b.index + 1);
        &self.execution.out.times[..count]
    }

    pub fn channels(&self) -> impl ExactSizeIterator<Item = SessionChannel<'_>> {
        let count = self.times().len();
        self.execution
            .out
            .channels
            .iter()
            .map(move |trace| SessionChannel {
                name: &trace.name,
                unit: &trace.unit,
                values: &trace.values[..count],
            })
    }

    /// Only completely published boundaries are observable, including
    /// after a terminal error in a later step.
    pub fn events(&self) -> &[Event] {
        let list = &self.execution.out.events;
        let count = self
            .latest()
            .map_or(0, |b| list.partition_point(|event| event.time <= b.time));
        &list[..count]
    }

    pub fn ticks(&self) -> impl Iterator<Item = (&str, &[f64])> {
        let latest = self.latest();
        self.execution
            .out
            .ticks
            .iter()
            .filter_map(move |(name, stamps)| {
                let last = latest?.time;
                let count = stamps.partition_point(|&tick| tick <= last);
                (count > 0).then_some((name.as_str(), &stamps[..count]))
            })
    }

    pub fn resume(&mut self) -> Result<()> {
        match self.status {
            SessionStatus::Paused | SessionStatus::Running => {
                self.status = SessionStatus::Running;
                Ok(())
            }
            SessionStatus::Finished => Err("G_SESSION simulation already finished".into()),
            SessionStatus::Failed => Err(self.terminal_error()),
        }
    }

    pub fn pause(&mut self) {
        if self.status == SessionStatus::Running {
            self.status = SessionStatus::Paused;
        }
    }

    /// Drive a resumed session for one published boundary. If paused, this
    /// is a no-op and returns None. No external clock is read by the engine.
    pub fn advance(&mut self) -> Result<Option<ObservableBoundary>> {
        match self.status {
            SessionStatus::Running => self.advance_one(),
            SessionStatus::Paused | SessionStatus::Finished => Ok(None),
            SessionStatus::Failed => Err(self.terminal_error()),
        }
    }

    /// Advance exactly one published boundary while remaining paused,
    /// unless this boundary is the end of the graph.
    pub fn step(&mut self) -> Result<Option<ObservableBoundary>> {
        match self.status {
            SessionStatus::Paused => self.advance_one(),
            SessionStatus::Running => Err("G_SESSION pause before single stepping".into()),
            SessionStatus::Finished => Ok(None),
            SessionStatus::Failed => Err(self.terminal_error()),
        }
    }

    fn terminal_error(&self) -> String {
        self.failure
            .clone()
            .unwrap_or_else(|| "G_SESSION simulation failed".into())
    }

    fn advance_one(&mut self) -> Result<Option<ObservableBoundary>> {
        match self.execution.advance(&self.graph) {
            Ok(sample) => {
                if self.execution.cursor == self.execution.calendar.len() {
                    self.status = SessionStatus::Finished;
                }
                Ok(sample)
            }
            Err(error) => {
                self.status = SessionStatus::Failed;
                self.failure = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Consume a successfully completed session and obtain the same
    /// complete result as the one-shot runner. No integration is done here.
    pub fn into_run(self) -> Result<GraphRun> {
        if self.status == SessionStatus::Failed {
            return Err(self.terminal_error());
        }
        if self.status != SessionStatus::Finished {
            return Err("G_SESSION simulation has not completed".into());
        }
        self.execution.into_run(self.graph.method)
    }
}

struct Execution {
    calendar: Vec<f64>,
    cursor: usize,
    time: f64,
    x: Vec<f64>,
    stepper: Stepper,
    mem: Vec<Memory>,
    work: Cell<usize>,
    rhs_uses: Vec<bool>,
    out: Recording,
    latest: Option<ObservableBoundary>,
}
impl Execution {
    fn new(graph: &Graph) -> Result<Self> {
        let calendar = calendar(graph)?;
        let out = Recording {
            times: Vec::with_capacity(calendar.len()),
            events: Vec::new(),
            ticks: BTreeMap::new(),
            channels: graph
                .sinks
                .iter()
                .map(|&i| {
                    let d = &graph.blocks[i].desc;
                    Trace {
                        name: d.id.clone(),
                        unit: d.unit.clone(),
                        values: Vec::with_capacity(calendar.len()),
                    }
                })
                .collect(),
        };
        Ok(Self {
            calendar,
            cursor: 0,
            time: 0.,
            x: graph.states.clone(),
            stepper: Stepper::default(),
            mem: graph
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
            work: Cell::new(limits::MODEL_WORK),
            rhs_uses: rhs_dependencies(graph),
            out,
            latest: None,
        })
    }

    fn advance(&mut self, graph: &Graph) -> Result<Option<ObservableBoundary>> {
        let Some(&edge) = self.calendar.get(self.cursor) else {
            return Ok(None);
        };
        let mut context = Context {
            graph,
            mem: &mut self.mem,
            work: &self.work,
            rhs_uses: &self.rhs_uses,
        };
        let prior_events = self.out.events.len();
        let event_time = context.interval(
            self.time,
            edge,
            &mut self.x,
            &mut self.stepper,
            &mut self.out,
        )?;
        let (time, kind) = if let Some(time) = event_time {
            (time, BoundaryKind::Event)
        } else {
            let (y, restart) = context.sample(edge, &self.x, &mut self.out.ticks)?;
            if restart {
                self.stepper.restart();
            }
            self.out.push(graph, edge, &y)?;
            self.cursor += 1;
            (edge, BoundaryKind::Calendar)
        };
        self.time = time;
        let boundary = ObservableBoundary {
            index: self.out.times.len() - 1,
            time,
            kind,
            events: self.out.events.len() - prior_events,
            accepted_steps: self.stepper.accepted,
            rejected_steps: self.stepper.rejected,
        };
        self.latest = Some(boundary);
        Ok(Some(boundary))
    }

    fn into_run(self, solver: Solver) -> Result<GraphRun> {
        Ok(GraphRun {
            waves: Waveforms::new(self.out.times, self.out.channels)?,
            events: self.out.events,
            ticks: self.out.ticks,
            accepted: self.stepper.accepted,
            rejected: self.stepper.rejected,
            solver,
        })
    }
}

impl Graph {
    pub fn run(&self) -> Result<GraphRun> {
        let mut execution = Execution::new(self)?;
        while execution.advance(self)?.is_some() {}
        execution.into_run(self.method)
    }
}
