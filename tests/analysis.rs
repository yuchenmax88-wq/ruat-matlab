use ruat::{
    Catalog,
    Interpolation::*,
    Model, Waveforms,
    validation::{Tolerance, observed_order},
};
use std::process::Command;
#[test]
fn metrics_are_reference_relative_and_finite() {
    let tol = Tolerance::new(0.01, 0.1).unwrap();
    let r = tol.compare(&[0.005, 111., 0.], &[0., 100., 0.]).unwrap();
    assert_eq!((r.failures, r.first_failure, r.worst), (1, Some(1), 1));
    assert_eq!(r.max_abs, 11.);
    assert!((r.rms - (121.000025_f64 / 3.).sqrt()).abs() < 1e-12);
    assert!(Tolerance::new(-1., 0.).is_err());
    assert!(tol.compare(&[], &[]).is_err());
    assert!(tol.compare(&[1.], &[f64::NAN]).is_err());
    assert!(tol.compare(&[1.], &[1., 2.]).is_err());
    assert!(!tol.passes(f64::INFINITY, 1.));
    assert!(observed_order(0., 1., 2.).is_err());
    assert!((observed_order(16., 1., 2.).unwrap() - 4.).abs() < 1e-12)
}
#[test]
fn nonuniform_time_and_strict_comparison() {
    let s = "time_s,sensor_1_mV,I_A\n0,0,5\n0.5,1,2\n2,4,0\n";
    let w = Waveforms::parse_csv(s).unwrap();
    let v = w.signal("sensor_1").unwrap();
    assert_eq!(v.unit(), "mV");
    assert_eq!(v.sample(1., Hold).unwrap(), 1.);
    assert_eq!(v.sample(1., Linear).unwrap(), 2.);
    assert_eq!(v.sample(2., Hold).unwrap(), 4.);
    assert_eq!(v.integral().unwrap(), 4.);
    assert_eq!(
        v.resample(&[0., 0.5, 1., 2.], Linear).unwrap(),
        vec![0., 1., 2., 4.]
    );
    for t in [-0.1, 2.1, f64::NAN] {
        assert!(v.sample(t, Linear).is_err())
    }
    for bad in [
        "time_s,x_V\n",
        "time_s,x_V,x_A\n0,0,0",
        "time_s,x_V\n0,1\n0,2",
        "time_s,x_V\n0,NaN",
        "time_s,x_V\n0,1,2",
        "time_s,x_V\n1,2\n0,1",
        "t,x_V\n0,1",
    ] {
        assert!(Waveforms::parse_csv(bad).is_err(), "{bad}")
    }
    let tol = Tolerance::new(0., 0.).unwrap();
    for other in [
        s.replace("mV", "V"),
        s.replace("0.5", "0.4"),
        s.replace("I_A", "J_A"),
    ] {
        assert!(
            w.compare(&Waveforms::parse_csv(&other).unwrap(), tol)
                .is_err()
        )
    }
}
#[test]
fn waveform_round_trip() {
    let run = ruat::Project::parse(include_str!("../projects/filter.ruat"))
        .unwrap()
        .run()
        .unwrap();
    let csv = ruat::report::csv(&run);
    let wave = Waveforms::parse_csv(&csv).unwrap();
    let direct = Waveforms::from_run(&run).unwrap();
    for (_, metrics) in direct
        .compare(&wave, Tolerance::new(0., 0.).unwrap())
        .unwrap()
    {
        assert_eq!(metrics.failures, 0)
    }
    assert_eq!(wave.signal("Vc").unwrap().sample(0., Linear).unwrap(), 0.);
}
#[test]
fn cli_comparison_and_sampling() {
    let dir = std::env::temp_dir().join(format!("ruat-signals-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let cli = |args: &[&str], code| {
        let o = Command::new(env!("CARGO_BIN_EXE_ruat"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        let s = String::from_utf8(o.stdout).unwrap();
        assert_eq!(o.status.code(), Some(code), "{s}");
        s
    };
    std::fs::write(dir.join("expected.csv"), "time_s,x_V\n0,0\n1,2\n").unwrap();
    std::fs::write(dir.join("actual.csv"), "time_s,x_V\n0,0\n1,2.01\n").unwrap();
    assert!(cli(&["sample", "expected.csv", "x", "linear", "0.5"], 0).contains("\"value\":1"));
    assert!(cli(&["verify", "actual.csv", "expected.csv", "0", "0.01"], 0).contains("\"pass\""));
    assert!(
        cli(&["verify", "actual.csv", "expected.csv", "0.001", "0"], 1)
            .contains("\"first_failure\":1")
    );
    cli(&["verify", "actual.csv", "expected.csv", "-1", "0"], 2);
    cli(&["sample", "actual.csv", "x", "linear", "2.1"], 2);
    for x in ["expected.csv", "actual.csv"] {
        std::fs::remove_file(dir.join(x)).unwrap()
    }
    std::fs::remove_dir(dir).unwrap();
}
// Independent Taylor series of x'=v, v'=100(1-x²)v-x near the initial boundary layer.
// Coefficients include h^n, so there are no high powers of 100 at evaluation.
fn vdp_reference(h: f64, n: usize) -> [f64; 2] {
    let (mut a, mut b, mut square) = (vec![2.], vec![0.], vec![]);
    for k in 0..n {
        square.push((0..=k).map(|i| a[i] * a[k - i]).sum::<f64>());
        let conv = (0..=k).map(|i| square[i] * b[k - i]).sum::<f64>();
        let factor = h / (k + 1) as f64;
        a.push(factor * b[k]);
        b.push(factor * (100. * (b[k] - conv) - a[k]));
    }
    [a.iter().sum(), b.iter().sum()]
}
#[test]
fn van_der_pol_initial_layer_rk4_order() {
    let db = Catalog::parse("id\tvalue\tunit\tsource\nT0\t1\ts\tanalytic\n").unwrap();
    let mut errors = Vec::new();
    for n in [40, 80] {
        let dt = 0.01 / n as f64;
        let m = format!(
            "ruat 1\nstep {dt} {n}\nuse tau T0\nstate x 2 1\nstate v 0 1\nrate x = v/tau\nrate v = (100*(1-x*x)*v-x)/tau\ntrace x 1\ntrace v 1"
        );
        let r = Model::parse(&db, &m).unwrap().run().unwrap();
        let mut reference = [vec![], vec![]];
        for k in 0..=n {
            let t = k as f64 * dt;
            let y = vdp_reference(t, 64);
            let check = vdp_reference(t, 96);
            for i in 0..2 {
                assert!((y[i] - check[i]).abs() < 1e-15);
                reference[i].push(y[i]);
            }
        }
        let tol = Tolerance::new(1e-9, 0.).unwrap();
        for (trace, gold) in r.traces.iter().zip(&reference) {
            let m = tol.compare(&trace.values, gold).unwrap();
            assert_eq!(m.failures, 0, "{m:?}");
            if trace.name == "v" {
                errors.push(m.max_abs)
            }
        }
    }
    let p = observed_order(errors[0], errors[1], 2.).unwrap();
    println!("Van der Pol errors={errors:?} order={p}");
    assert!((3.8..4.2).contains(&p))
}
