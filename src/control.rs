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
fn conv(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut p = vec![0.; a.len() + b.len() - 1];
    for (i, u) in a.iter().enumerate() {
        for (j, v) in b.iter().enumerate() {
            p[i + j] += u * v;
        }
    }
    p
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
        Self::new(conv(&self.num, &next.num), conv(&self.den, &next.den))
    }
    /// G/(1 + GH), negative feedback.
    pub fn feedback(&self, h: &Self) -> Result<Self> {
        let mut den = conv(&self.den, &h.den);
        let loop_num = conv(&self.num, &h.num);
        for (d, n) in den.iter_mut().rev().zip(loop_num.iter().rev()) {
            *d += n;
        }
        if den[0] == 0. {
            return Err("singular direct feedthrough loop".into());
        }
        Self::new(conv(&self.num, &h.den), den)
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
    /// Boundary is deliberately inconclusive (including imaginary-axis poles).
    pub fn stability(&self, margin: f64) -> Result<Stability> {
        if !margin.is_finite() || margin < 0. {
            return Err("invalid stability margin".into());
        }
        let p = self.poles()?;
        Ok(if p.iter().any(|z| z.re > margin) {
            Stability::Unstable
        } else if p.iter().any(|z| z.re >= -margin) {
            Stability::Boundary
        } else {
            Stability::Stable
        })
    }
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
            x[1] - (e - x[1]) * (-period / self.tau).exp_m1()
        };
        let next = [x[0] + period * i, filter];
        checked(&next)?;
        Ok((u, next))
    }
}
