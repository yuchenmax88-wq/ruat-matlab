//! Comparison always uses the independently supplied reference for relative scaling.
use crate::Result;

#[derive(Clone, Copy, Debug)]
pub struct Tolerance {
    abs: f64,
    rel: f64,
}
#[derive(Debug)]
pub struct Metrics {
    pub max_abs: f64,
    pub rms: f64,
    pub worst: usize,
    pub failures: usize,
    pub first_failure: Option<usize>,
}
impl Tolerance {
    pub fn new(abs: f64, rel: f64) -> Result<Self> {
        if [abs, rel].iter().any(|x| !x.is_finite() || *x < 0.) {
            return Err("tolerances must be finite and nonnegative".into());
        }
        Ok(Self { abs, rel })
    }
    pub fn passes(self, actual: f64, reference: f64) -> bool {
        if !actual.is_finite() || !reference.is_finite() {
            return false;
        }
        let delta = (actual - reference).abs();
        let limit = self.abs + self.rel * reference.abs();
        if delta.is_finite() || limit.is_finite() {
            return delta <= limit;
        }
        // Only possible with opposite signs. Divide through before summing.
        let d = actual.abs().max(reference.abs());
        (actual / d - reference / d).abs() <= self.abs / d + self.rel * (reference.abs() / d)
    }
    pub fn compare(self, actual: &[f64], reference: &[f64]) -> Result<Metrics> {
        if actual.is_empty() || actual.len() != reference.len() {
            return Err("need equal nonempty samples".into());
        }
        let mut m = Metrics {
            max_abs: 0.,
            rms: 0.,
            worst: 0,
            failures: 0,
            first_failure: None,
        };
        let mut sum = 0.;
        for (i, (&a, &b)) in actual.iter().zip(reference).enumerate() {
            let err = (a - b).abs();
            if !err.is_finite() {
                return Err(format!("nonfinite error at sample {i}"));
            }
            if err > m.max_abs {
                sum = sum * (m.max_abs / err).powi(2) + 1.;
                m.max_abs = err;
                m.worst = i;
            } else if err != 0. {
                sum += (err / m.max_abs).powi(2)
            }
            if !self.passes(a, b) {
                m.failures += 1;
                m.first_failure.get_or_insert(i);
            }
        }
        m.rms = m.max_abs * (sum / actual.len() as f64).sqrt();
        Ok(m)
    }
}
pub fn observed_order(coarse: f64, fine: f64, step_ratio: f64) -> Result<f64> {
    if [coarse, fine, step_ratio]
        .iter()
        .any(|v| *v <= 0. || !v.is_finite())
        || step_ratio <= 1.
    {
        return Err("positive errors and step ratio > 1 required".into());
    }
    Ok((coarse.ln() - fine.ln()) / step_ratio.ln())
}
