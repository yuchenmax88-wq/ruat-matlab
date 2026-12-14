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

/// Dense Newton corrector with numerical Jacobian. A small update alone
/// does not certify convergence: re-evaluate the actual residual.
fn newton(x: &[f64], mut residual: impl FnMut(&[f64]) -> Result<Vec<f64>>) -> Result<Vec<f64>> {
    let n = x.len();
    let mut y = size(n, x.to_vec())?;
    for _ in 0..12 {
        let r = size(n, residual(&y)?)?;
        if r.iter()
            .zip(&y)
            .all(|(r, v)| r.abs() <= 1e-12_f64 * (1. + v.abs()))
        {
            return Ok(y);
        }
        let mut a = vec![0.; n * n];
        for j in 0..n {
            let mut z = y.clone();
            z[j] += f64::EPSILON.sqrt() * (1. + z[j].abs());
            let d = z[j] - y[j];
            let q = size(n, residual(&z)?)?;
            for i in 0..n {
                a[i * n + j] = (q[i] - r[i]) / d;
            }
        }
        let delta = Matrix::new(n, n, a)?
            .solve(&Matrix::new(n, 1, r)?)
            .map_err(|e| format!("Newton did not converge: {e}"))?;
        for (v, d) in y.iter_mut().zip(delta.values()) {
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

#[derive(Default)]
pub(crate) struct Stepper {
    pub accepted: usize,
    pub rejected: usize,
    previous: Option<(f64, Vec<f64>)>,
    next: Option<f64>,
}
impl Stepper {
    pub fn restart(&mut self) {
        self.previous = None;
        self.next = None;
    }
    pub fn commit(&mut self, h: f64, x: &[f64]) {
        self.accepted += 1;
        self.previous = Some((h, x.to_vec()));
    }
    pub fn advance(
        &mut self,
        method: Solver,
        t: f64,
        until: f64,
        x: &[f64],
        mut f: impl FnMut(f64, &[f64]) -> Result<Vec<f64>>,
    ) -> Result<(f64, Vec<f64>)> {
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
            let (y, err) = self
                .trial(method, t, h, x, &mut f)
                .map_err(|e| format!("{} t={t} h={h}: {e}", method.name()))?;
            if let Solver::Rk45 { min, max, .. } = method {
                if !err.is_finite() {
                    return Err(format!("RK45 invalid error t={t} h={h}"));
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

    pub fn trial(
        &self,
        method: Solver,
        t: f64,
        h: f64,
        x: &[f64],
        mut f: impl FnMut(f64, &[f64]) -> Result<Vec<f64>>,
    ) -> Result<(Vec<f64>, f64)> {
        let n = x.len();
        if matches!(method, Solver::Backward | Solver::Bdf2) {
            // Variable step BDF2 is zero-stable only with bounded ratios.
            // Restart with backward Euler on discontinuities or large changes.
            let hist = self
                .previous
                .as_ref()
                .filter(|(prev, _)| method == Solver::Bdf2 && (0.5..=2.).contains(&(h / prev)));
            let y = newton(x, |y| {
                let d = size(n, f(t + h, y)?)?;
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
            return Ok((y, 0.));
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
        };
        k.push(size(n, f(t, x)?)?);
        if method == Solver::Euler {
            return Ok((stage(&k, &[1.])?, 0.));
        }
        if matches!(method, Solver::Rk2 | Solver::Rk4) {
            k.push(size(n, f(t + h / 2., &stage(&k, &[0.5])?)?)?);
            if method == Solver::Rk2 {
                return Ok((stage(&k, &[0., 1.])?, 0.));
            }
            k.push(size(n, f(t + h / 2., &stage(&k, &[0., 0.5])?)?)?);
            k.push(size(n, f(t + h, &stage(&k, &[0., 0., 1.])?)?)?);
            return Ok((stage(&k, &[1. / 6., 1. / 3., 1. / 3., 1. / 6.])?, 0.));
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
            k.push(size(n, f(t + c * h, &stage(&k, a)?)?)?);
        }
        let y = stage(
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
        k.push(size(n, f(t + h, &y)?)?);
        let z = stage(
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
            let bound = abs + rel * x[i].abs().max(y[i].abs());
            if !bound.is_finite() {
                return Err("RK45 error bound overflow".into());
            }
            err = err.max((y[i] - z[i]).abs() / bound);
        }
        Ok((y, err))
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
            let (end, y) = steps.advance(method, t, until, &x, &mut rhs)?;
            steps.commit(end - t, &x);
            x = y;
            t = end;
        }
        values.push(x.clone());
    }
    Ok(values)
}
