//! One independent time-domain sinusoid; no phasors or mixed-source model.
use super::*;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub(super) struct Sinusoid {
    offset_v: f64,
    peak_v: f64,
    frequency_hz: f64,
    omega_rad_s: f64,
    phase_rad: f64,
}

fn range_scalar(value: &str, unit: &str, expected: &str) -> Result<f64> {
    si(value, unit, expected).map_err(|message| match message.strip_prefix("P_NUMERIC ") {
        Some(reason) => format!("P_AC_RANGE {reason}"),
        None => message,
    })
}

impl Sinusoid {
    pub(super) fn parse(
        offset: [&str; 2],
        peak: [&str; 2],
        freq: [&str; 2],
        phase: [&str; 2],
    ) -> Result<Self> {
        let offset_v = range_scalar(offset[0], offset[1], "V")?;
        let peak_v = range_scalar(peak[0], peak[1], "V")?;
        let (high, low) = (offset_v + peak_v, offset_v - peak_v);
        if peak_v <= 0. || !high.is_finite() || !low.is_finite() || low == high {
            return Err(
                "P_AC_RANGE positive peak amplitude needs a finite representable offset envelope"
                    .into(),
            );
        }
        let frequency = Unit::parse(freq[1]).map_err(|e| format!("P_UNIT {e}"))?;
        let raw = range_scalar(freq[0], "1", "1")?;
        let (frequency_hz, omega_rad_s) = match frequency.kind {
            Kind::Frequency if freq[1].ends_with("Hz") && !freq[1].contains(['*', '/', '^']) => {
                let hz = frequency
                    .to_si(raw)
                    .map_err(|e| format!("P_AC_RANGE {e}"))?;
                (hz, TAU * hz)
            }
            Kind::AngularSpeed if freq[1] == "rad/s" => (raw / TAU, raw),
            _ => {
                return Err(
                    "P_UNIT use explicit frequency Hz (including SI prefix) or literal rad/s"
                        .into(),
                );
            }
        };
        if !(0. < frequency_hz && frequency_hz <= 1_000_000.)
            || !omega_rad_s.is_finite()
            || omega_rad_s <= 0.
        {
            return Err("P_AC_RANGE source frequency must be in (0, 1 MHz]".into());
        }
        if !matches!(phase[1], "rad" | "deg") {
            return Err("P_UNIT source phase needs literal rad or deg".into());
        }
        let punit = Unit::parse(phase[1]).map_err(|e| format!("P_UNIT {e}"))?;
        let phase_rad = punit
            .to_si(range_scalar(phase[0], "1", "1")?)
            .map_err(|e| format!("P_AC_RANGE {e}"))?;
        if phase_rad.abs() > TAU {
            return Err("P_AC_RANGE source phase magnitude may not exceed one turn".into());
        }
        Ok(Self {
            offset_v,
            peak_v,
            frequency_hz,
            omega_rad_s,
            phase_rad,
        })
    }

    pub(super) fn at(self, t: f64) -> Result<f64> {
        let angle = finite(
            self.omega_rad_s.mul_add(t, self.phase_rad),
            "sinusoidal phase",
        )?;
        finite(
            self.peak_v.mul_add(angle.sin(), self.offset_v),
            "sinusoidal terminal voltage",
        )
    }

    fn check_steps(self, grid: &[f64]) -> Result<()> {
        let h = grid.windows(2).map(|x| x[1] - x[0]).fold(0_f64, f64::max);
        if h * self.omega_rad_s > 0.05 {
            return Err("P_AC_STEP actual output step exceeds 0.05 radians of source phase".into());
        }
        Ok(())
    }

    fn json(self, name: &str) -> String {
        format!(
            r#"{{"source":{},"offset_v":{},"peak_amplitude_v":{},"frequency_hz":{},"angular_frequency_rad_s":{},"phase_rad":{}}}"#,
            quote(name),
            self.offset_v,
            self.peak_v,
            self.frequency_hz,
            self.omega_rad_s,
            self.phase_rad
        )
    }
}

impl Physics {
    pub(super) fn sinusoid(&self) -> Option<(&str, Sinusoid)> {
        self.branches
            .iter()
            .find_map(|(name, branch)| match branch.device {
                Element::Sine(wave) => Some((name.as_str(), wave)),
                _ => None,
            })
    }

    pub(super) fn simulate_ac(&self, label: &str, wave: Sinusoid) -> Result<PhysicsRun> {
        let (step, end) = self.timing.ok_or("P_TIME missing time")?;
        let grid = grid(step, end)?;
        if grid
            .len()
            .saturating_mul(self.nodes.len() + self.branches.len() + 1)
            > AUDIT_ROWS
        {
            return Err("P_LIMIT electrical audit row budget exceeded".into());
        }
        wave.check_steps(&grid)?;
        let circuit = network::Prepared::new(self)?;
        circuit.check_steps(&grid)?;
        let [vc0, il0] = circuit.initial();
        let initial_energy = circuit.stored(vc0, il0)?;
        let rlc = match (circuit.capacitor(), circuit.inductor()) {
            (Some(_), Some(_)) => true,
            (None, None) => false,
            _ => return Err("P_AC_TOPOLOGY unsupported storage configuration".into()),
        };
        // The forcing is evaluated at each actual RK4 substage, not at a
        // cached left endpoint or on a separately interpolated waveform.
        let output = ode::solve(ode::Solver::Rk4, &grid, &[vc0, il0, 0., 0.], |t, state| {
            let s = circuit.at_sinusoid(state[0], state[1], wave.at(t)?)?;
            Ok(vec![s.dvc, s.dil, s.delivered, s.loss])
        })
        .map_err(|e| format!("P_DYNAMIC {e}"))?;
        let names: &[(&str, &str)] = if rlc {
            &[
                ("Vc", "V"),
                ("IL", "A"),
                ("IC", "A"),
                ("VL", "V"),
                ("E_source", "J"),
                ("E_resistor", "J"),
                ("E_capacitor", "J"),
                ("E_inductor", "J"),
                ("E_balance", "J"),
            ]
        } else {
            &[
                ("Vs", "V"),
                ("Is", "A"),
                ("E_source", "J"),
                ("E_resistor", "J"),
                ("E_balance", "J"),
            ]
        };
        let mut traces = names
            .iter()
            .map(|&(name, unit)| Trace {
                name: name.into(),
                unit: unit.into(),
                values: Vec::with_capacity(grid.len()),
            })
            .collect::<Vec<_>>();
        let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
        let (mut max_kcl, mut max_power, mut max_energy) = (0_f64, 0_f64, 0_f64);
        let mut final_sample = None;
        for (&time, x) in grid.iter().zip(&output) {
            let s = circuit.at_sinusoid(x[0], x[1], wave.at(time)?)?;
            let [ec, el] = circuit.stored(x[0], x[1])?;
            let defect = finite(
                x[2] - x[3] + (initial_energy[0] - ec) + (initial_energy[1] - el),
                "AC energy ledger",
            )?;
            let budget = finite(
                x[2].abs() + x[3].abs() + ec + el + initial_energy[0] + initial_energy[1],
                "AC energy residual scale",
            )?;
            if defect.abs() > 1e-11 + 1e-7 * budget {
                return Err("P_ENERGY signed electrical ledger did not close".into());
            }
            max_kcl = max_kcl.max(s.kcl);
            max_power = max_power.max(s.power_error);
            max_energy = max_energy.max(defect.abs());
            if rlc {
                for (trace, v) in traces
                    .iter_mut()
                    .zip([x[0], x[1], s.ic, s.vl, x[2], x[3], ec, el, defect])
                {
                    trace.values.push(v);
                }
            } else {
                let (v, i) = circuit.source_reading(&s, label)?;
                for (trace, v) in traces.iter_mut().zip([v, i, x[2], x[3], defect]) {
                    trace.values.push(v);
                }
            }
            circuit.append_audit(&mut audit, time, &s)?;
            final_sample = Some(s);
        }
        let final_state = output.last().ok_or("P_TIME empty AC output grid")?;
        let final_sample = final_sample.ok_or("P_TIME empty AC audit")?;
        let (nodes, branches) = circuit.final_json(&final_sample);
        let (variant, cap, ind) = if rlc {
            (
                "dynamic_rlc_ac",
                quote(
                    circuit
                        .capacitor()
                        .ok_or("P_AC_TOPOLOGY missing capacitor")?,
                ),
                quote(circuit.inductor().ok_or("P_AC_TOPOLOGY missing inductor")?),
            )
        } else {
            ("resistive_ac", "null".into(), "null".into())
        };
        let json = format!(
            concat!(
                r#"{{"schema":1,"format":"ruat-physics 1","variant":"{}","status":"unchecked","samples":{},"#,
                r#""excitation":{},"capacitor":{},"inductor":{},"initial_energy_j":{},"max_kcl_a":{},"#,
                r#""max_abs_power_balance_w":{},"max_abs_energy_defect_j":{},"#,
                r#""final_source_energy_j":{},"final_resistor_energy_j":{},"final_voltages_v":{{{}}},"final_branches":{{{}}}}}"#
            ),
            variant,
            grid.len(),
            wave.json(label),
            cap,
            ind,
            finite(initial_energy[0] + initial_energy[1], "initial energy")?,
            max_kcl,
            max_power,
            max_energy,
            final_state[2],
            final_state[3],
            nodes,
            branches
        );
        Ok(PhysicsRun {
            waves: Waveforms::new(grid, traces)?,
            audit,
            json,
        })
    }
}
