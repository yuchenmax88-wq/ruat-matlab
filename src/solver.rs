use crate::Result;
use crate::model::{Binding, Model};

#[derive(Debug, Clone)]
pub struct Trace {
    pub name: String,
    pub unit: String,
    pub values: Vec<f64>,
}
#[derive(Debug)]
pub struct Check {
    pub name: String,
    pub sample: usize,
    pub reference: f64,
    pub tolerance: f64,
    pub actual: f64,
}
impl Check {
    pub fn passes(&self) -> bool {
        crate::validation::Tolerance::new(self.tolerance, 0.)
            .is_ok_and(|t| t.passes(self.actual, self.reference))
    }
}

#[derive(Debug)]
pub struct Run {
    pub dt: f64,
    pub samples: usize,
    pub bindings: Vec<Binding>,
    pub traces: Vec<Trace>,
    pub checks: Vec<Check>,
}
impl Run {
    pub fn status(&self) -> &'static str {
        if self.checks.is_empty() {
            "unchecked"
        } else if self.checks.iter().all(Check::passes) {
            "pass"
        } else {
            "fail"
        }
    }
}
impl Model {
    /// Classical fourth order Runge-Kutta. Each stage sees the same snapshot of all states.
    pub fn run(&self) -> Result<Run> {
        if self.states.is_empty() {
            return Err("empty model".into());
        }
        let mut v = self.program.initial.clone();
        let mut traces: Vec<_> = self
            .traces
            .iter()
            .map(|o| Trace {
                name: o.name.clone(),
                unit: o.unit.clone(),
                values: Vec::with_capacity(self.steps + 1),
            })
            .collect();
        self.integrate(&mut v, |values| {
            for (tr, obs) in traces.iter_mut().zip(&self.traces) {
                tr.values.push(obs.display.from_si(values[obs.index])?);
            }
            Ok(())
        })?;
        let checks = self
            .targets
            .iter()
            .map(|e| {
                let tr = &traces[e.channel];
                Check {
                    name: tr.name.clone(),
                    sample: e.sample,
                    reference: e.value,
                    tolerance: e.tolerance,
                    actual: tr.values[e.sample],
                }
            })
            .collect();
        Ok(Run {
            dt: self.dt,
            samples: self.steps + 1,
            bindings: self.bindings.clone(),
            traces,
            checks,
        })
    }

    /// Shared RK4 loop. Parameter grids only read the terminal state from v.
    pub(crate) fn integrate(
        &self,
        v: &mut [f64],
        mut observe: impl FnMut(&[f64]) -> Result<()>,
    ) -> Result<()> {
        let mut base: Vec<_> = self.states.iter().map(|s| v[s.index]).collect();
        let mut slopes = vec![[0.; 4]; base.len()];
        for sample in 0..=self.steps {
            let time = sample as f64 * self.dt;
            for (k, offset) in [0., 0.5, 0.5, 1.].into_iter().enumerate() {
                v[0] = time + offset * self.dt;
                for (i, st) in self.states.iter().enumerate() {
                    let x = if k == 0 {
                        base[i]
                    } else {
                        base[i] + self.dt * offset * slopes[i][k - 1]
                    };
                    if !x.is_finite() {
                        return Err(format!("non-finite {} near step {sample}", st.name));
                    }
                    v[st.index] = x;
                }
                self.program
                    .evaluate(v)
                    .map_err(|e| format!("step {sample}, stage {}: {e}", k + 1))?;
                if k == 0 {
                    observe(v)?;
                    if sample == self.steps {
                        break;
                    }
                }
                for (i, st) in self.states.iter().enumerate() {
                    slopes[i][k] = v[st.rate.ok_or("missing derivative")?];
                }
            }
            if sample != self.steps {
                for (x, &[a, b, c, d]) in base.iter_mut().zip(&slopes) {
                    *x += self.dt * ((a + d) / 6. + (b + c) / 3.);
                }
            }
        }

        Ok(())
    }
}
