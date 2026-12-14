//! Independent, fixed-condition oracles for the seven v0.4 demonstration projects.
//! See docs/ACCEPTANCE.md. No constants here are fitted to solver output.
use ruat::{Catalog, Model, Result, Waveforms, graph::Graph, report::quote, validation::Tolerance};

#[derive(Default)]
pub struct Report {
    rows: Vec<String>,
    failures: usize,
}

impl Report {
    pub fn passed(&self) -> bool {
        !self.rows.is_empty() && self.failures == 0
    }

    pub fn json(&self) -> String {
        let status = if self.passed() { "pass" } else { "fail" };
        format!(
            r#"{{"schema":1,"suite":"ruat-0.4-ideal-v1","status":"{status}","failures":{},"checks":[{}]}}"#,
            self.failures,
            self.rows.join(",")
        )
    }

    fn compare(
        &mut self,
        case: &str,
        name: &str,
        unit: &str,
        actual: &[f64],
        expected: &[f64],
        abs: f64,
    ) -> Result<()> {
        let m = Tolerance::new(abs, 0.)?
            .compare(actual, expected)
            .map_err(|e| format!("{case}.{name}: {e}"))?;
        self.failures += m.failures;
        let i = m.worst;
        self.rows.push(format!(
            concat!(
                r#"{{"case":{},"quantity":{},"unit":{},"samples":{},"abs_tol":{},"max_abs":{},"rms":{},"#,
                r#""worst":{},"actual":{},"reference":{},"failures":{}}}"#
            ),
            quote(case), quote(name), quote(unit), actual.len(), abs, m.max_abs, m.rms, i, actual[i], expected[i], m.failures,
        ));
        Ok(())
    }

    fn curves<const N: usize>(
        &mut self,
        case: &str,
        waves: &Waveforms,
        t: &[f64],
        channels: [(&str, &str, f64); N],
        reference: impl Fn(f64) -> [f64; N],
    ) -> Result<()> {
        let times = waves.signal(channels[0].0)?.time();
        self.compare(case, "time", "s", times, t, 2e-14)?;
        let samples: Vec<_> = t.iter().copied().map(reference).collect();
        for (j, (name, unit, abs)) in channels.into_iter().enumerate() {
            let signal = waves.signal(name)?;
            if signal.unit() != unit {
                return Err(format!(
                    "{case}.{name}: expected {unit}, got {}",
                    signal.unit()
                ));
            }
            let expected: Vec<_> = samples.iter().map(|s| s[j]).collect();
            self.compare(case, name, unit, signal.values(), &expected, abs)?;
        }
        Ok(())
    }

    fn scalar(
        &mut self,
        case: &str,
        name: &str,
        unit: &str,
        actual: f64,
        expected: f64,
        abs: f64,
    ) -> Result<()> {
        self.compare(case, name, unit, &[actual], &[expected], abs)
    }
}

fn grid(steps: usize, dt: f64) -> Vec<f64> {
    (0..=steps).map(|k| k as f64 * dt).collect()
}

fn rc(t: f64) -> [f64; 2] {
    [-5. * (-1000. * t).exp_m1(), 0.005 * (-1000. * t).exp()]
}

fn rlc(t: f64) -> [f64; 2] {
    let w = 960000_f64.sqrt();
    let (s, c) = (w * t).sin_cos();
    let envelope = (-200. * t).exp();
    [
        5. * (1. - envelope * (c + 200. * s / w)),
        500. * s * envelope / w,
    ]
}

// x=(i,w), A=[[-1,-1.5],[2,-1]], (A+I)^2=-3I.
// Each step contributes (I-exp(A*t)) times the equilibrium change.
fn motor(t: f64) -> [f64; 3] {
    let response = |t: f64, i: f64, w: f64| {
        let a = 3_f64.sqrt();
        let (s, c) = (a * t).sin_cos();
        let d = (-t).exp();
        (
            i - d * (i * c - 1.5 * w * s / a),
            w - d * (w * c + 2. * i * s / a),
        )
    };
    let (mut i, mut w) = response(t, 4., 8.);
    if t >= 8. {
        let (di, dw) = response(t - 8., 0.75, -0.5);
        i += di;
        w += dw;
    }
    [w, i, 8. - w]
}

// Conditional integration, filtered derivative on error. Before release, power
// is 1.5 W; the switching time solves 6.75 exp(-t)+0.5625 exp(-4t)=3.8125.
// After release the exact poles are -1, -3, -6. See the derivation in the guide.
fn temperature(t: f64) -> [f64; 2] {
    const RELEASE: f64 = 0.585_540_465_261_764;
    if t < RELEASE {
        return [-1.5 * (-t).exp_m1(), 1.5];
    }
    let modes = |t: f64, a: f64, b: f64, c: f64| {
        let x = a * (-t).exp();
        let y = b * (-3. * t).exp();
        let z = c * (-6. * t).exp();
        (x + y + z, -2. * y - 5. * z)
    };
    let (dy, dp) = modes(
        t - RELEASE,
        -0.181_834_183_842_225,
        -0.088_955_143_924_989_38,
        -0.064_417_942_430_004_23,
    );
    let mut rise = 1. + dy;
    let mut power = 1. + dp;
    if t >= 8. {
        let (dy, dp) = modes(t - 8., -0.075, 1. / 24., 1. / 30.);
        rise += dy;
        power += 0.25 + dp;
    }
    [rise, power]
}

fn tank(t: f64) -> [f64; 2] {
    let release = std::f64::consts::LN_2;
    if t < release {
        return [-1.5 * (-t).exp_m1(), 1.5];
    }
    let step = |start: f64| -(-3. * (t - start).max(0.)).exp_m1();
    let h = 1. - 0.25 * (-3. * (t - release)).exp() - 0.1 * (step(4.) - step(8.));
    [h, 3. - 2. * h]
}

fn spring(t: f64) -> [f64; 3] {
    let (s, c) = (2. * t).sin_cos();
    let x = (-t).exp() * (c + 0.5 * s);
    let v = -2.5 * (-t).exp() * s;
    [x, v, 2.5 * x * x + 0.5 * v * v]
}

fn run(input: &str) -> Result<Waveforms> {
    Ok(Graph::parse(input)?.run()?.waves)
}

fn circuits(report: &mut Report) -> Result<()> {
    type Curve = fn(f64) -> [f64; 2];
    let db = Catalog::parse(include_str!("../data/catalog.tsv"))?;
    for (case, graph, model, n, abs_i, curve) in [
        (
            "rc",
            include_str!("../projects/rc.graph"),
            include_str!("../projects/rc.ruat"),
            500,
            1e-11,
            rc as Curve,
        ),
        (
            "rlc",
            include_str!("../projects/rlc.graph"),
            include_str!("../projects/rlc.ruat"),
            3000,
            1e-9,
            rlc as Curve,
        ),
    ] {
        let t = grid(n, 1e-5);
        let eq = Model::parse(&db, model)?.run()?;
        if eq.status() != "pass" {
            return Err(format!("{case}: existing equation checks did not pass"));
        }
        let data = Waveforms::from_run(&eq)?;
        let graph = run(graph)?;
        let spec = [("Vc", "V", 1e-8), ("I", "A", abs_i)];
        report.curves(&format!("{case}.equation"), &data, &t, spec, curve)?;
        report.curves(&format!("{case}.graph"), &graph, &t, spec, curve)?;
        for (name, unit, abs) in spec {
            report.compare(
                &format!("{case}.graph_vs_equation"),
                name,
                unit,
                graph.signal(name)?.values(),
                data.signal(name)?.values(),
                abs,
            )?;
        }
    }
    Ok(())
}

// Last excursion, not first entry: all remaining samples in this segment
// must stay inside the 2% band. No implicit extrapolation between samples.
fn settled(values: &[f64], dt: f64) -> Result<f64> {
    let index = values
        .iter()
        .rposition(|v| (v - 1.).abs() > 0.02)
        .map_or(0, |i| i + 1);
    if index == values.len() {
        return Err("response did not settle".into());
    }
    Ok(index as f64 * dt)
}

fn regulation(report: &mut Report) -> Result<()> {
    for (case, src, dt, n, end, channel, ref_fn, response_tol, power_tol, t_set, t_recover) in [
        (
            "temperature",
            include_str!("../projects/temperature.graph"),
            0.0005,
            32000,
            16000,
            [("rise", "K"), ("power", "W")],
            temperature as fn(f64) -> [f64; 2],
            2e-4,
            8e-4,
            2.799,
            1.2785,
        ),
        (
            "tank",
            include_str!("../projects/tank.graph"),
            0.001,
            12000,
            4000,
            [("level", "m"), ("flow", "m^3/s")],
            tank as fn(f64) -> [f64; 2],
            2e-7,
            4e-7,
            1.536,
            0.537,
        ),
    ] {
        let waves = run(src)?;
        let [(y, unit), (u, drive_unit)] = channel;
        report.curves(
            case,
            &waves,
            &grid(n, dt),
            [(y, unit, response_tol), (u, drive_unit, power_tol)],
            ref_fn,
        )?;
        let output = waves.signal(y)?;
        let v = output.values();
        let peak = v[..end].iter().copied().fold(1., f64::max);
        let drive = waves.signal(u)?;
        let limit = drive
            .values()
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        report.scalar(case, "saturation", drive_unit, limit, 1.5, 1e-12)?;
        report.scalar(case, "overshoot", unit, peak - 1., 0., response_tol)?;
        report.scalar(
            case,
            "settled_2pct",
            "s",
            settled(&v[..end], dt)?,
            t_set,
            0.01,
        )?;
        let recovery = &v[(8. / dt).round() as usize..];
        report.scalar(
            case,
            "recovered_2pct",
            "s",
            settled(recovery, dt)?,
            t_recover,
            0.01,
        )?;
    }
    Ok(())
}

fn mechanics(report: &mut Report) -> Result<()> {
    let dc = run(include_str!("../projects/motor.graph"))?;
    report.curves(
        "motor",
        &dc,
        &grid(3200, 0.005),
        [
            ("speed", "rad/s", 2e-8),
            ("armature", "A", 2e-8),
            ("tracking", "rad/s", 2e-8),
        ],
        motor,
    )?;
    let tracking = dc.signal("tracking")?;
    report.scalar(
        "motor",
        "preload_error",
        "rad/s",
        tracking.values()[1600],
        0.,
        0.005,
    )?;
    report.scalar(
        "motor",
        "loaded_error",
        "rad/s",
        tracking.values()[3200],
        0.5,
        0.001,
    )?;

    let response = run(include_str!("../projects/spring.graph"))?;
    report.curves(
        "spring",
        &response,
        &grid(1600, 0.005),
        [("x", "m", 1e-8), ("v", "m/s", 1e-8), ("energy", "J", 1e-8)],
        spring,
    )?;
    let energy = response.signal("energy")?;
    let increase = energy
        .values()
        .windows(2)
        .map(|p| p[1] - p[0])
        .fold(0., f64::max);
    report.scalar("spring", "max_energy_increase", "J", increase, 0., 1e-12)?;
    let x = response.signal("x")?;
    let crossings = x
        .values()
        .windows(2)
        .enumerate()
        .filter(|(_, p)| p[0] > 0. && p[1] <= 0.)
        .map(|(i, p)| 0.005 * (i as f64 + p[0] / (p[0] - p[1])))
        .collect::<Vec<_>>();
    if crossings.len() < 2 {
        return Err("spring: missing down crossings".into());
    }
    let wd = std::f64::consts::TAU / (crossings[1] - crossings[0]);
    report.scalar("spring", "damped_frequency", "rad/s", wd, 2., 1e-5)?;
    report.scalar(
        "spring",
        "natural_frequency",
        "rad/s",
        wd.hypot(1.),
        5_f64.sqrt(),
        1e-5,
    )
}

fn digital(report: &mut Report) -> Result<()> {
    let src = include_str!("../projects/digital.graph");
    let result = Graph::parse(src)?.run()?;
    for (id, steps, dt) in [("transport", 6, 0.002), ("sampler", 4, 0.003)] {
        let ticks = result
            .ticks
            .get(id)
            .ok_or_else(|| format!("missing {id} ticks"))?;
        report.compare("digital", id, "s", ticks, &grid(steps, dt), 1e-15)?;
    }
    let t = [0., 0.002, 0.003, 0.004, 0.006, 0.008, 0.009, 0.010, 0.012];
    let output = result.waves.signal("output")?;
    report.compare("digital", "time", "s", output.time(), &t, 1e-15)?;
    for (name, expected) in [
        ("command", [1., 3., 4., 5., 7., 9., 10., 11., 13.]),
        ("held", [1., 1., 3., 3., 4., 4., 6., 6., 7.]),
        ("output", [0., 1., 1., 1., 3., 4., 4., 4., 6.]),
    ] {
        let s = result.waves.signal(name)?;
        if s.unit() != "V" {
            return Err(format!("digital.{name}: expected V"));
        }
        report.compare("digital", name, "V", s.values(), &expected, 1e-12)?;
    }
    Ok(())
}

pub fn evaluate() -> Result<Report> {
    let mut report = Report::default();
    circuits(&mut report)?;
    mechanics(&mut report)?;
    regulation(&mut report)?;
    digital(&mut report)?;
    Ok(report)
}

#[cfg(test)]
#[test]
fn interior_error_fails_even_when_legacy_checkpoints_still_pass() {
    let db = Catalog::parse(include_str!("../data/catalog.tsv")).unwrap();
    let mut run = Model::parse(&db, include_str!("../projects/rc.ruat"))
        .unwrap()
        .run()
        .unwrap();
    assert!(run.checks.iter().all(|c| c.sample != 250));
    run.traces[0].values[250] += 0.001;
    let waves = Waveforms::from_run(&run).unwrap();
    let mut report = Report::default();
    report
        .curves(
            "rc.corrupt",
            &waves,
            &grid(500, 1e-5),
            [("Vc", "V", 1e-8), ("I", "A", 1e-11)],
            rc,
        )
        .unwrap();
    assert!(!report.passed());
    assert_eq!(report.failures, 1);
    assert!(report.json().contains(r#""worst":250"#));
}
