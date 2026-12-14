//! One-step kernels for explicit ODEs. A trial never commits the clock,
//! signals or history. Time and step arguments are in seconds.
use crate::{Matrix, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Solver {
    Euler,
    Rk2,
    Rk4,
    Rk45 {
        abs: f64,
        rel: f64,
        min: f64,
        max: f64,
    },
    Backward,
    Bdf2,
    Discrete,
}

impl Solver {
    pub fn validate(self) -> Result<()> {
        if let Self::Rk45 { abs, rel, min, max } = self
            && (![abs, rel, min, max].iter().all(|v| v.is_finite())
                || abs <= 0.
                || rel < 0.
                || min <= 0.
                || max < min)
        {
            return Err("RK45 requires finite abs>0 rel>=0 0<min<=max".into());
        }
        Ok(())
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Euler => "euler",
            Self::Rk2 => "rk2",
            Self::Rk4 => "rk4",
            Self::Rk45 { .. } => "rk45",
            Self::Backward => "backward",
            Self::Bdf2 => "bdf2",
            Self::Discrete => "discrete",
        }
    }
}
fn finite(x: Vec<f64>) -> Result<Vec<f64>> {
    if x.iter().any(|a| !a.is_finite()) {
        Err("non-finite solver state".into())
    } else {
        Ok(x)
    }
}
fn size(n: usize, x: Vec<f64>) -> Result<Vec<f64>> {
    if n != x.len() || n == 0 || n > 64 {
        return Err("invalid solver vector dimension".into());
    }
    finite(x)
}

/// Dense Newton in scaled coordinates. Probe columns at their state
/// scale and equilibrate residual rows before pivoting. Accept only when
/// both the scaled residual and the estimated state correction are small.
fn newton(x: &[f64], mut residual: impl FnMut(&[f64]) -> Result<Vec<f64>>) -> Result<Vec<f64>> {
    let n = x.len();
    let mut y = size(n, x.to_vec())?;
    let mut last = vec![0_f64; n];
    for _ in 0..12 {
        let r = size(n, residual(&y)?)?;
        if r.iter().all(|&v| v == 0.) {
            return Ok(y);
        }
        let scale: Vec<_> = (0..n)
            .map(|j| x[j].abs().max(y[j].abs()).max(last[j].abs()))
            .collect();
        // A zero unknown has no units-derived scale. A unit perturbation
        // reference is only for estimating a column, never for acceptance.
        let probe: Vec<_> = scale
            .iter()
            .map(|&s| if s == 0. { 1. } else { s })
            .collect();
        let mut a = vec![0.; n * n];
        for j in 0..n {
            let mut z = y.clone();
            let step = (f64::EPSILON.sqrt() * probe[j]).max(f64::from_bits(1));
            let forward = z[j] + step;
            z[j] = if forward.is_finite() && forward != z[j] {
                forward
            } else {
                z[j] - step
            };
            let d = (z[j] - y[j]) / probe[j];
            let q = size(n, residual(&z)?)?;
            for i in 0..n {
                a[i * n + j] = (q[i] - r[i]) / d;
            }
        }
        let mut residual_ok = true;
        let mut b = Vec::with_capacity(n);
        for (i, row) in a.chunks_exact_mut(n).enumerate() {
            let norm = row.iter().map(|v| v.abs()).fold(0., f64::max);
            if norm == 0. || !norm.is_finite() {
                return Err(format!(
                    "Newton did not converge: singular or non-finite row {}",
                    i + 1
                ));
            }
            for v in row.iter_mut() {
                *v /= norm;
            }
            let scaled = r[i] / norm;
            // Only known/observed state scales contribute to the residual
            // certification, even when unscaled zero columns were probed.
            let signal = row
                .iter()
                .zip(&scale)
                .filter(|(_, s)| **s != 0.)
                .map(|(v, _)| v.abs())
                .fold(0., f64::max);
            residual_ok &= scaled.abs() <= 1e-12 * signal;
            b.push(scaled);
        }
        let delta = Matrix::new(n, n, a)?
            .solve(&Matrix::new(n, 1, b)?)
            .map_err(|e| format!("Newton did not converge: {e}"))?;
        for j in 0..n {
            last[j] = delta.values()[j] * probe[j];
        }
        if residual_ok && last.iter().zip(&scale).all(|(d, s)| d.abs() <= 1e-12 * s) {
            return Ok(y);
        }
        for (v, d) in y.iter_mut().zip(&last) {
            *v -= d;
        }
        y = finite(y)?;
    }
    Err("Newton did not converge within 12 iterations".into())
}

/// Check a proposed initial pair without moving locked initial data.
pub fn consistent(residual: &[f64], abs: f64) -> Result<()> {
    if residual.is_empty()
        || residual.len() > 64
        || !abs.is_finite()
        || abs < 0.
        || residual.iter().any(|v| !v.is_finite() || v.abs() > abs)
    {
        Err("inconsistent initial residual".into())
    } else {
        Ok(())
    }
}

/// Implicit residual adapter for a single backward-Euler step. Differencing
/// the composite residual includes both F_y and F_y'/h. This is not an index
/// reduction method or a general DAE initialization algorithm.
pub fn backward_residual(
    t: f64,
    x: &[f64],
    h: f64,
    mut f: impl FnMut(f64, &[f64], &[f64]) -> Result<Vec<f64>>,
) -> Result<Vec<f64>> {
    if !t.is_finite() || h <= 0. || !(t + h).is_finite() || t + h <= t {
        return Err("invalid residual step".into());
    }
    newton(x, |y| {
        let d = finite(y.iter().zip(x).map(|(v, b)| (v - b) / h).collect())?;
        f(t + h, y, &d)
    })
    .map_err(|e| format!("residual t={t} h={h}: {e}"))
}

/// Only arithmetic overflow from provisional numerical evaluation is
/// retryable. Model/domain, budget, shape and starting-point errors abort.
pub(crate) enum TrialError {
    Fatal(String),
    Numeric(String),
}
impl TrialError {
    pub fn retryable(&self) -> bool {
        matches!(self, Self::Numeric(_))
    }
}
impl From<String> for TrialError {
    fn from(s: String) -> Self {
        Self::Fatal(s)
    }
}
impl From<&str> for TrialError {
    fn from(s: &str) -> Self {
        Self::Fatal(s.into())
    }
}
impl From<TrialError> for String {
    fn from(e: TrialError) -> Self {
        match e {
            TrialError::Fatal(s) | TrialError::Numeric(s) => s,
        }
    }
}
pub(crate) type Trial<T> = std::result::Result<T, TrialError>;
fn slope(n: usize, r: Trial<Vec<f64>>, provisional: bool) -> Trial<Vec<f64>> {
    let map = |e: TrialError| {
        if provisional {
            e
        } else {
            TrialError::Fatal(e.into())
        }
    };
    let y = r.map_err(map)?;
    if y.len() != n || n == 0 || n > 64 {
        return Err("invalid solver vector dimension".into());
    }
    finite(y).map_err(|e| map(TrialError::Numeric(e)))
}

/// TwoSum recovers the round-off from a finite addition. The low part
/// accompanies accepted explicit steps only; rejected trials are pure.
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let up = s - a;
    (s, (a - (s - up)) + (b - up))
}
pub(crate) struct TrialStep {
    pub state: Vec<f64>,
    pub low: Vec<f64>,
    pub error: f64,
}

#[derive(Default)]
pub(crate) struct Stepper {
    pub accepted: usize,
    pub rejected: usize,
    previous: Option<(f64, Vec<f64>)>,
    low: Vec<f64>,
    next: Option<f64>,
}
impl Stepper {
    pub fn restart(&mut self) {
        self.previous = None;
        self.next = None;
    }
    pub fn commit(&mut self, h: f64, x: &[f64], low: Vec<f64>) {
        self.accepted += 1;
        self.previous = Some((h, x.to_vec()));
        self.low = low;
    }
    pub fn low(&self, i: usize) -> f64 {
        self.low.get(i).copied().unwrap_or(0.)
    }
    pub fn advance(
        &mut self,
        method: Solver,
        t: f64,
        until: f64,
        x: &[f64],
        mut f: impl FnMut(f64, &[f64]) -> Trial<Vec<f64>>,
    ) -> Result<(f64, TrialStep)> {
        let mut h = self.next.unwrap_or(until - t).min(until - t);
        if let Solver::Rk45 { max, .. } = method {
            h = h.min(max)
        }
        loop {
            let end = if h == until - t {
                until
            } else {
                (t + h).min(until)
            };
            if end <= t || !end.is_finite() || self.accepted + self.rejected >= 1_000_000 {
                return Err(format!("step limit t={t} h={h}"));
            }
            h = end - t;
            let y = match self.trial(method, t, end, x, &mut f) {
                Ok(pair) => pair,
                Err(TrialError::Numeric(e)) if matches!(method, Solver::Rk45 { .. }) => {
                    let cut = self.retry_half(method, t, end, "trial", &e)?;
                    h = cut - t;
                    continue;
                }
                Err(e) => {
                    return Err(format!(
                        "{} t={t} h={h}: {}",
                        method.name(),
                        String::from(e)
                    ));
                }
            };
            if let Solver::Rk45 { min, max, .. } = method {
                let err = y.error;
                if !err.is_finite() {
                    let cut =
                        self.retry_half(method, t, end, "trial", "embedded difference overflow")?;
                    h = cut - t;
                    continue;
                }
                let factor = (0.9 * err.powf(-0.2)).clamp(0.2, 5.);
                let next = (h * factor).clamp(min, max);
                self.next = Some(next);
                if err > 1. {
                    self.rejected += 1;
                    if next >= h {
                        return Err(format!("RK45 minimum step t={t} h={h} error={err}"));
                    }
                    h = next;
                    continue;
                }
            }
            return Ok((end, y));
        }
    }

    /// Reject an otherwise accepted endpoint when an interior event trial
    /// fails its own embedded estimate; no sample or history has been committed.
    pub fn retry_half(
        &mut self,
        method: Solver,
        t: f64,
        end: f64,
        kind: &str,
        reason: &str,
    ) -> Result<f64> {
        let Solver::Rk45 { min, .. } = method else {
            return Err("trial rejection without adaptive solver".into());
        };
        let h = end - t;
        let next = (0.5 * h).max(min);
        self.rejected += 1;
        let cut = t + next;
        if cut <= t || cut >= end {
            return Err(format!("RK45 {kind} minimum step t={t} h={h}: {reason}"));
        }
        self.next = Some(next);
        Ok(cut)
    }

    pub fn trial(
        &self,
        method: Solver,
        t: f64,
        end: f64,
        x: &[f64],
        mut f: impl FnMut(f64, &[f64]) -> Trial<Vec<f64>>,
    ) -> Trial<TrialStep> {
        let (h, h_low) = two_sum(end, -t);
        let n = x.len();
        if matches!(method, Solver::Backward | Solver::Bdf2) {
            // Variable step BDF2 is zero-stable only with bounded ratios.
            // Restart with backward Euler on discontinuities or large changes.
            let hist = self.previous.as_ref().filter(|(prev, _)| {
                let eps = 8. * f64::EPSILON;
                method == Solver::Bdf2 && (0.5 - eps..=2. + eps).contains(&(h / prev))
            });
            let y = newton(x, |y| {
                let d = size(n, f(end, y).map_err(String::from)?)?;
                Ok((0..n)
                    .map(|i| {
                        if let Some((prev, z)) = hist {
                            let r = h / prev;
                            (1. + 2. * r) / (1. + r) * (y[i] - x[i])
                                - r * r / (1. + r) * (x[i] - z[i])
                                - h * d[i]
                        } else {
                            y[i] - x[i] - h * d[i]
                        }
                    })
                    .collect())
            })?;
            return Ok(TrialStep {
                state: y,
                low: vec![0.; n],
                error: 0.,
            });
        }
        // Dormand-Prince embedded 5(4) pair; each RHS sees a complete
        // snapshot of the coupled states, even on rejected steps.
        let mut k = Vec::<Vec<f64>>::new();
        let stage = |k: &[Vec<f64>], a: &[f64]| {
            finite(
                (0..n)
                    .map(|i| x[i] + h * a.iter().zip(k).map(|(c, d)| c * d[i]).sum::<f64>())
                    .collect(),
            )
            .map_err(TrialError::Numeric)
        };
        // The weights of a completed step sum mathematically to 1.
        // Preserve exact constant slopes and carry the rounding from
        // increments without substituting a fuzzy guard threshold.
        let final_stage = |k: &[Vec<f64>], a: &[f64]| -> Trial<TrialStep> {
            let mut state = Vec::with_capacity(n);
            let mut low = Vec::with_capacity(n);
            for i in 0..n {
                let first = k[0][i];
                let rate = if k.iter().all(|d| d[i] == first) {
                    first
                } else {
                    a.iter().zip(k).map(|(c, d)| c * d[i]).sum::<f64>()
                };
                let delta = h * rate;
                let delta_low = h.mul_add(rate, -delta) + h_low * rate;
                let (s, err) = two_sum(x[i], delta);
                let (v, r) = two_sum(s, (err + delta_low) + self.low(i));
                if !v.is_finite() || !r.is_finite() {
                    return Err(TrialError::Numeric("non-finite solver state".into()));
                }
                state.push(v);
                low.push(r);
            }
            Ok(TrialStep {
                state,
                low,
                error: 0.,
            })
        };
        k.push(slope(n, f(t, x), false)?);
        if method == Solver::Euler {
            return final_stage(&k, &[1.]);
        }
        if matches!(method, Solver::Rk2 | Solver::Rk4) {
            k.push(slope(n, f(t + h / 2., &stage(&k, &[0.5])?), true)?);
            if method == Solver::Rk2 {
                return final_stage(&k, &[0., 1.]);
            }
            k.push(slope(n, f(t + h / 2., &stage(&k, &[0., 0.5])?), true)?);
            k.push(slope(n, f(end, &stage(&k, &[0., 0., 1.])?), true)?);
            return final_stage(&k, &[1. / 6., 1. / 3., 1. / 3., 1. / 6.]);
        }
        let Solver::Rk45 { abs, rel, .. } = method else {
            return Err("discrete solver cannot integrate states".into());
        };
        for (c, a) in [
            (1. / 5., &[1. / 5.][..]),
            (3. / 10., &[3. / 40., 9. / 40.][..]),
            (4. / 5., &[44. / 45., -56. / 15., 32. / 9.][..]),
            (
                8. / 9.,
                &[
                    19372. / 6561.,
                    -25360. / 2187.,
                    64448. / 6561.,
                    -212. / 729.,
                ][..],
            ),
            (
                1.,
                &[
                    9017. / 3168.,
                    -355. / 33.,
                    46732. / 5247.,
                    49. / 176.,
                    -5103. / 18656.,
                ][..],
            ),
        ] {
            let at = if c == 1. { end } else { t + c * h };
            k.push(slope(n, f(at, &stage(&k, a)?), true)?);
        }
        let mut y = final_stage(
            &k,
            &[
                35. / 384.,
                0.,
                500. / 1113.,
                125. / 192.,
                -2187. / 6784.,
                11. / 84.,
            ],
        )?;
        k.push(slope(n, f(end, &y.state), true)?);
        let z = final_stage(
            &k,
            &[
                5179. / 57600.,
                0.,
                7571. / 16695.,
                393. / 640.,
                -92097. / 339200.,
                187. / 2100.,
                1. / 40.,
            ],
        )?;
        let mut err = 0_f64;
        for i in 0..n {
            let bound = abs + rel * x[i].abs().max(y.state[i].abs());
            if !bound.is_finite() {
                return Err("RK45 error bound overflow".into());
            }
            let diff = (y.state[i] - z.state[i]) + (y.low[i] - z.low[i]);
            err = err.max(diff.abs() / bound);
        }
        y.error = err;
        Ok(y)
    }
}

/// Integrate an ODE on an externally supplied, strictly increasing output axis.
pub fn solve(
    method: Solver,
    times: &[f64],
    initial: &[f64],
    mut rhs: impl FnMut(f64, &[f64]) -> Result<Vec<f64>>,
) -> Result<Vec<Vec<f64>>> {
    method.validate()?;
    if times.is_empty()
        || times.len() > crate::limits::SAMPLES
        || !times[0].is_finite()
        || times
            .windows(2)
            .any(|p| p[1] <= p[0] || !(p[1] - p[0]).is_finite())
    {
        return Err("invalid solver time axis".into());
    }
    let mut x = size(initial.len(), initial.to_vec())?;
    let mut steps = Stepper::default();
    let mut values = vec![x.clone()];
    let mut t = times[0];
    for &until in &times[1..] {
        while t < until {
            let (end, y) = steps.advance(method, t, until, &x, |t, x| {
                rhs(t, x).map_err(TrialError::Fatal)
            })?;
            steps.commit(end - t, &x, y.low);
            x = y.state;
            t = end;
        }
        values.push(x.clone());
    }
    Ok(values)
}
