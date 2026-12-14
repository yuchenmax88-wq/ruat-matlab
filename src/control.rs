//! Continuous SISO systems. Coefficients are real, SI, in descending
//! powers of s. Interconnections never cancel poles implicitly.
use crate::{
    Complex64 as C, Result,
    ode::{self, Solver},
};

fn checked(values: &[f64]) -> Result<()> {
    if values.iter().any(|x| !x.is_finite()) {
        Err("non-finite control value".into())
    } else {
        Ok(())
    }
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
#[derive(Debug, Clone)]
pub struct StateSpace {
    a: Vec<f64>,
    b: Vec<f64>,
    c: Vec<f64>,
    d: f64,
}
impl StateSpace {
    /// Row-major A, one input and one output. Order zero is a static gain.
    pub fn new(a: Vec<f64>, b: Vec<f64>, c: Vec<f64>, d: f64) -> Result<Self> {
        let n = b.len();
        if n > 16 || a.len() != n * n || c.len() != n {
            return Err("state space dimension mismatch or order >16".into());
        }
        for v in [&a, &b, &c] {
            checked(v)?;
        }
        checked(&[d])?;
        Ok(Self { a, b, c, d })
    }
    pub fn order(&self) -> usize {
        self.b.len()
    }
    pub fn direct(&self) -> bool {
        self.d != 0.
    }
    pub fn output(&self, x: &[f64], u: f64) -> Result<f64> {
        if x.len() != self.order() {
            return Err("state dimension mismatch".into());
        }
        let y = dot(&self.c, x) + self.d * u;
        checked(&[y])?;
        Ok(y)
    }
    pub fn derivative(&self, x: &[f64], u: f64) -> Result<Vec<f64>> {
        if x.len() != self.order() {
            return Err("state dimension mismatch".into());
        }
        checked(&[u])?;
        let y: Vec<_> = self
            .a
            .chunks(self.order().max(1))
            .zip(&self.b)
            .map(|(a, b)| dot(a, x) + b * u)
            .collect();
        checked(&y)?;
        Ok(y)
    }
    pub fn step(&self, times: &[f64], solver: Solver) -> Result<Vec<f64>> {
        self.response(times, solver, false)
    }
    /// Regular impulse response for strictly proper systems. Dirac impulses
    /// cannot be encoded by a finite sample; do not silently omit D δ(t).
    pub fn impulse(&self, times: &[f64], solver: Solver) -> Result<Vec<f64>> {
        self.response(times, solver, true)
    }
    fn response(&self, times: &[f64], solver: Solver, impulse: bool) -> Result<Vec<f64>> {
        if impulse && self.direct() {
            return Err("impulse contains a Dirac term".into());
        }
        if times.first() != Some(&0.) {
            return Err("response times must begin at zero".into());
        }
        let u = if impulse { 0. } else { 1. };
        let x = if impulse {
            self.b.clone()
        } else {
            vec![0.; self.order()]
        };
        if x.is_empty() {
            solver.validate()?;
            if times.len() > crate::limits::SAMPLES
                || times.windows(2).any(|p| p[1] <= p[0] || !p[1].is_finite())
            {
                return Err("invalid solver time axis".into());
            }
            return Ok(vec![u * self.d; times.len()]);
        }
        ode::solve(solver, times, &x, |_, x| self.derivative(x, u))?
            .iter()
            .map(|x| self.output(x, u))
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct Transfer {
    num: Vec<f64>,
    den: Vec<f64>,
}
#[derive(Debug, Clone, Copy)]
pub struct Frequency {
    pub omega: f64,
    pub response: C,
    pub db: f64,
    pub phase_deg: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stability {
    Stable,
    Unstable,
    Boundary,
}
fn polynomial(mut a: Vec<f64>) -> Result<Vec<f64>> {
    if a.is_empty() || a.len() > 17 {
        return Err("need polynomial of order 0..16".into());
    }
    checked(&a)?;
    let skip = a.iter().position(|v| *v != 0.).unwrap_or(a.len() - 1);
    a.drain(..skip);
    Ok(a)
}
// Exponent of the least-significant nonzero bit of a finite nonzero f64.
fn low_bit(x: f64) -> i32 {
    let bits = x.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1 << 52) - 1);
    if exponent == 0 {
        -1074 + fraction.trailing_zeros() as i32
    } else {
        exponent - 1075 + (fraction | (1 << 52)).trailing_zeros() as i32
    }
}

fn conv(a: &[f64], b: &[f64]) -> Result<Vec<f64>> {
    let mut p = vec![0.; a.len() + b.len() - 1];
    for (i, &u) in a.iter().enumerate() {
        for (j, &v) in b.iter().enumerate() {
            let product = u * v;
            if !product.is_finite()
                || (product.abs() < f64::MIN_POSITIVE
                    && u != 0.
                    && v != 0.
                    && low_bit(u) + low_bit(v) < -1074)
            {
                return Err("transfer coefficient product out of range".into());
            }
            p[i + j] += product;
        }
    }
    checked(&p)?;
    Ok(p)
}

impl Transfer {
    pub fn new(num: Vec<f64>, den: Vec<f64>) -> Result<Self> {
        let num = polynomial(num)?;
        let den = polynomial(den)?;
        if den[0] == 0. || num.len() > den.len() {
            return Err("expected proper transfer and nonzero denominator".into());
        }
        Ok(Self { num, den })
    }
    pub fn series(&self, next: &Self) -> Result<Self> {
        self.interconnect(next, false)
    }

    /// G/(1 + GH), negative feedback.
    pub fn feedback(&self, h: &Self) -> Result<Self> {
        self.interconnect(h, true)
    }

    fn interconnect(&self, other: &Self, feedback: bool) -> Result<Self> {
        let combine = |a: &Self, b: &Self| -> Result<(Vec<f64>, Vec<f64>)> {
            let mut den = conv(&a.den, &b.den)?;
            if feedback {
                let loop_num = conv(&a.num, &b.num)?;
                for (d, n) in den.iter_mut().rev().zip(loop_num.iter().rev()) {
                    *d += n;
                }
                checked(&den)?;
            }
            let num = conv(&a.num, if feedback { &b.den } else { &b.num })?;
            Ok((num, den))
        };
        // Ordinary inputs retain the original coefficient representation.
        // If products leave the exponent range, retry with one exact shared
        // power of two per transfer; this leaves both interconnection
        // formulas invariant. Never drop a coefficient to make it fit.
        let (num, den) =
            combine(self, other).or_else(|_| combine(&self.scaled()?, &other.scaled()?))?;
        if feedback && den[0] == 0. {
            return Err("singular direct feedthrough loop".into());
        }
        Self::new(num, den)
    }

    fn scaled(&self) -> Result<Self> {
        let max = self
            .num
            .iter()
            .chain(&self.den)
            .map(|x| x.abs())
            .fold(0., f64::max);
        let bits = max.to_bits();
        let exponent = bits & (0x7ff << 52);
        let scale = f64::from_bits(if exponent == 0 {
            1 << (63 - bits.leading_zeros())
        } else {
            exponent
        });
        let scale_coefficients = |p: &[f64]| -> Result<Vec<f64>> {
            p.iter()
                .map(|&x| {
                    let y = x / scale;
                    if y * scale != x {
                        return Err("transfer coefficient scaling would lose precision".into());
                    }
                    Ok(y)
                })
                .collect()
        };
        Self::new(
            scale_coefficients(&self.num)?,
            scale_coefficients(&self.den)?,
        )
    }

    pub fn state_space(&self) -> Result<StateSpace> {
        let n = self.den.len() - 1;
        let mut num = vec![0.; n + 1];
        for (a, b) in num.iter_mut().rev().zip(self.num.iter().rev()) {
            *a = *b / self.den[0]
        }
        let d = num[0];
        let mut a = vec![0.; n * n];
        let mut b = vec![0.; n];
        let mut c = vec![0.; n];
        for i in 0..n {
            let ratio = self.den[i + 1] / self.den[0];
            a[i] = -ratio;
            if i > 0 {
                a[i * n + i - 1] = 1.;
            }
            b[0] = 1.;
            c[i] = num[i + 1] - ratio * d;
        }
        StateSpace::new(a, b, c, d)
    }
    pub fn frequency(&self, omega: f64) -> Result<C> {
        if !omega.is_finite() || omega < 0. {
            return Err("expected nonnegative angular frequency".into());
        }
        let s = C { re: 0., im: omega };
        eval(&self.num, s).checked_div(eval(&self.den, s))
    }
    pub fn bode(&self, omega: &[f64]) -> Result<Vec<Frequency>> {
        if omega.is_empty() || omega.len() > crate::limits::SAMPLES {
            return Err("invalid Bode sweep size".into());
        }
        omega
            .iter()
            .map(|&w| {
                let z = self.frequency(w)?;
                let db = 20. * z.abs().log10();
                if !db.is_finite() {
                    return Err("zero or overflowing Bode magnitude".into());
                }
                Ok(Frequency {
                    omega: w,
                    response: z,
                    db,
                    phase_deg: z.angle().to_degrees(),
                })
            })
            .collect()
    }
    pub fn poles(&self) -> Result<Vec<C>> {
        roots(&self.den)
    }
    pub fn zeros(&self) -> Result<Vec<C>> {
        roots(&self.num)
    }
    /// Strictly outside the margin only when the shifted polynomial certifies it.
    /// Boundary includes poles in the margin and numerically inconclusive tests.
    pub fn stability(&self, margin: f64) -> Result<Stability> {
        if !margin.is_finite() || margin < 0. {
            return Err("invalid stability margin".into());
        }
        let left = shifted_hurwitz(&self.den, -margin);
        Ok(if left == Some(true) {
            Stability::Stable
        } else if (if margin == 0. {
            left
        } else {
            shifted_hurwitz(&self.den, margin)
        }) == Some(false)
        {
            Stability::Unstable
        } else {
            Stability::Boundary
        })
    }
}

// Enclose real arithmetic on the stored f64 coefficients, not coefficient
// uncertainty in the physical model. Overflow makes the test inconclusive.
#[derive(Clone, Copy)]
struct Interval(f64, f64);
impl Interval {
    const ZERO: Self = Self(0., 0.);

    fn exact(x: f64) -> Self {
        Self(x, x)
    }

    fn zero(self) -> bool {
        self.0 == 0. && self.1 == 0.
    }

    fn rounded(lo: f64, hi: f64) -> Option<Self> {
        let (lo, hi) = (lo.next_down(), hi.next_up());
        (lo.is_finite() && hi.is_finite()).then_some(Self(lo, hi))
    }

    fn add(self, rhs: Self) -> Option<Self> {
        if self.zero() {
            Some(rhs)
        } else if rhs.zero() {
            Some(self)
        } else {
            Self::rounded(self.0 + rhs.0, self.1 + rhs.1)
        }
    }

    fn negate(self) -> Self {
        Self(-self.1, -self.0)
    }

    fn extrema(self, rhs: Self, operation: impl Fn(f64, f64) -> f64) -> Option<Self> {
        let ends = [
            operation(self.0, rhs.0),
            operation(self.0, rhs.1),
            operation(self.1, rhs.0),
            operation(self.1, rhs.1),
        ];
        if ends.iter().any(|x| !x.is_finite()) {
            return None;
        }
        Self::rounded(
            ends.into_iter().fold(f64::INFINITY, f64::min),
            ends.into_iter().fold(f64::NEG_INFINITY, f64::max),
        )
    }

    fn mul(self, rhs: Self) -> Option<Self> {
        if self.zero() || rhs.zero() {
            Some(Self::ZERO)
        } else {
            self.extrema(rhs, |a, b| a * b)
        }
    }

    fn div_positive(self, rhs: Self) -> Option<Self> {
        debug_assert!(rhs.0 > 0.);
        self.extrema(rhs, |a, b| a / b)
    }
}

/// Routh's criterion for p(s + axis). A wholly positive first column
/// certifies all poles strictly to the left of axis. A negative pivot with
/// certified positive predecessors proves a pole strictly to its right:
/// that sign persists under an arbitrarily small further right shift, which
/// would have made the polynomial Hurwitz if there were only axis poles.
/// Without a reliable pivot, do not infer a side from rounded roots.
fn shifted_hurwitz(p: &[f64], axis: f64) -> Option<bool> {
    let sign = p[0].signum();
    let mut shifted: Vec<_> = p.iter().map(|x| Interval::exact(sign * x)).collect();
    if axis != 0. {
        // Horner translation; shifted[..i] has the current coefficients in
        // descending powers. The leading coefficient is unchanged.
        for i in 1..shifted.len() {
            for j in (1..=i).rev() {
                shifted[j] = shifted[j].add(shifted[j - 1].mul(Interval::exact(axis))?)?;
            }
        }
    }
    // With no roots strictly to the right, every real or conjugate
    // factor of the positively normalized polynomial is nonnegative
    // coefficientwise. This also detects right-hand poles such as +1 in
    // s^2 - 1, where the first non-leading Routh pivot is exactly zero.
    if shifted.iter().any(|c| c.1 < 0.) {
        return Some(false);
    }
    let n = shifted.len() - 1;
    let mut top: Vec<_> = shifted.iter().step_by(2).copied().collect();
    let mut row: Vec<_> = shifted.iter().skip(1).step_by(2).copied().collect();
    row.resize(top.len(), Interval::ZERO);
    let mut next = vec![Interval::ZERO; top.len()];
    for i in 0..n {
        let pivot = row[0];
        if pivot.1 < 0. {
            return Some(false);
        }
        if pivot.0 <= 0. {
            return None;
        }
        if i + 1 < n {
            // Swaps recycle two older rows, including their nonzero tails.
            // Every new row has a zero in the last (padding) column.
            next.fill(Interval::ZERO);
            for j in 0..top.len() - 1 {
                next[j] = if row[j + 1].zero() {
                    top[j + 1]
                } else {
                    top[j + 1].add(top[0].div_positive(pivot)?.mul(row[j + 1])?.negate())?
                };
            }
            std::mem::swap(&mut top, &mut row);
            std::mem::swap(&mut row, &mut next);
        }
    }
    Some(true)
}

fn mul(a: C, b: C) -> C {
    C {
        re: a.re * b.re - a.im * b.im,
        im: a.re * b.im + a.im * b.re,
    }
}
fn sub(a: C, b: C) -> C {
    C {
        re: a.re - b.re,
        im: a.im - b.im,
    }
}
fn real(re: f64) -> C {
    C { re, im: 0. }
}
fn eval(p: &[f64], x: C) -> C {
    p.iter().fold(real(0.), |z, &c| {
        let mut y = mul(z, x);
        y.re += c;
        y
    })
}
fn roots(p: &[f64]) -> Result<Vec<C>> {
    if p[0] == 0. {
        return Err("zero polynomial has no finite root list".into());
    }
    let v: Vec<_> = p.iter().map(|x| x / p[0]).collect();
    checked(&v)?;
    let found = match v.as_slice() {
        [_] => vec![],
        [_, b] => vec![real(-b)],
        [_, b, c] => {
            let d = b * b - 4. * c;
            if d < 0. {
                let w = (-d).sqrt() / 2.;
                vec![
                    C { re: -b / 2., im: w },
                    C {
                        re: -b / 2.,
                        im: -w,
                    },
                ]
            } else if d == 0. {
                vec![real(-b / 2.); 2]
            } else {
                let q = -0.5 * (b + d.sqrt().copysign(*b));
                vec![real(q), real(c / q)]
            }
        }
        _ => {
            // Simultaneous Durand-Kerner with a non-real starting rotation.
            // Multiple or badly conditioned roots can fail to separate.
            let n = v.len() - 1;
            let r = 1. + v[1..].iter().map(|x| x.abs()).fold(0., f64::max);
            let mut z: Vec<_> = (0..n)
                .map(|i| {
                    let angle = std::f64::consts::TAU * (0.25 + i as f64) / n as f64;
                    C {
                        re: r * angle.cos(),
                        im: r * angle.sin(),
                    }
                })
                .collect();
            let mut done = false;
            for _ in 0..512 {
                let old = z.clone();
                done = true;
                for (i, &x) in old.iter().enumerate() {
                    let mut den = real(1.);
                    for (j, &y) in old.iter().enumerate() {
                        if i != j {
                            den = mul(den, sub(x, y));
                        }
                    }
                    let d = eval(&v, x).checked_div(den)?;
                    z[i] = sub(x, d);
                    done &= d.abs() <= 1e-12 * (1. + x.abs());
                }
                if done {
                    break;
                }
            }
            if !done {
                return Err("polynomial root iteration did not converge".into());
            }
            z
        }
    };
    for &z in &found {
        let scale = v.iter().fold(0., |a, c| a * z.abs() + c.abs());
        let r = eval(&v, z).abs();
        checked(&[z.re, z.im, scale, r])?;
        if r > 1e-9 * scale {
            return Err("root residual too large".into());
        }
    }
    Ok(found)
}

/// Parallel P/PI/PD/PID, derivative filtered as Kd*s/(1+tau*s).
/// State is [integral contribution, filtered error]. Anti-windup prevents
/// integration in the direction of active saturation.
#[derive(Debug, Clone, Copy)]
pub struct Pid {
    kp: f64,
    ki: f64,
    kd: f64,
    tau: f64,
    min: f64,
    max: f64,
}
impl Pid {
    pub fn new(kp: f64, ki: f64, kd: f64, tau: f64, min: f64, max: f64) -> Result<Self> {
        checked(&[kp, ki, kd, tau, min, max])?;
        if tau < 0. || (kd != 0. && tau == 0.) || min >= max {
            return Err("invalid PID filter or limits".into());
        }
        Ok(Self {
            kp,
            ki,
            kd,
            tau,
            min,
            max,
        })
    }
    pub fn evaluate(self, e: f64, x: [f64; 2]) -> Result<(f64, [f64; 2])> {
        let d = if self.kd == 0. {
            0.
        } else {
            (e - x[1]) / self.tau
        };
        let raw = self.kp * e + x[0] + self.kd * d;
        let mut i = self.ki * e;
        checked(&[e, x[0], x[1], raw, i, d])?;
        if (raw >= self.max && i > 0.) || (raw <= self.min && i < 0.) {
            i = 0.;
        }
        Ok((raw.clamp(self.min, self.max), [i, d]))
    }
    /// Left rectangle integral, exact ZOH update of the filter.
    pub fn sample(self, e: f64, x: [f64; 2], period: f64) -> Result<(f64, [f64; 2])> {
        if !period.is_finite() || period <= 0. {
            return Err("invalid PID period".into());
        }
        let (u, [i, _]) = self.evaluate(e, x)?;
        let filter = if self.kd == 0. {
            x[1]
        } else {
            let exponent = -period / self.tau;
            let delta = x[1] - e;
            // Anchor the update at the endpoint with the larger weight.
            // expm1 preserves a short increment; exp retains a decayed
            // initial state when expm1 would round all the way to -1.
            if exponent >= -std::f64::consts::LN_2 {
                delta.mul_add(exponent.exp_m1(), x[1])
            } else {
                delta.mul_add(exponent.exp(), e)
            }
        };
        let next = [x[0] + period * i, filter];
        checked(&next)?;
        Ok((u, next))
    }
}
