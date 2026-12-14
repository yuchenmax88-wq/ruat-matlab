use ruat::{Catalog, Model, Run};
const DATA: &str = include_str!("../data/catalog.tsv");
const RC: &str = include_str!("../projects/rc.ruat");
const RL: &str = include_str!("../projects/rl.ruat");
const RLC: &str = include_str!("../projects/rlc.ruat");
fn run(input: &str) -> Run {
    Model::parse(&Catalog::parse(DATA).unwrap(), input)
        .unwrap()
        .run()
        .unwrap()
}
fn compare(run: &Run, expected_len: usize, idx: usize, limit: f64, f: impl Fn(f64) -> f64) {
    let v = &run.traces[idx].values;
    assert_eq!(v.len(), expected_len);
    assert_eq!(run.status(), "pass");
    let err = v
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let d = (x - f(i as f64 * run.dt)).abs();
            assert!(d.is_finite());
            d
        })
        .fold(0.0_f64, f64::max);
    println!(
        "{} {} samples max_abs={err:e} {}",
        run.traces[idx].name,
        v.len(),
        run.traces[idx].unit
    );
    assert!(err < limit)
}
#[test]
fn rc_full_curve() {
    let a = run(RC);
    compare(&a, 501, 0, 1e-8, |t| -5. * (-1000. * t).exp_m1());
    compare(&a, 501, 1, 1e-11, |t| 0.005 * (-1000. * t).exp());
}
#[test]
fn rl_full_curve() {
    let a = run(RL);
    compare(&a, 501, 0, 1e-9, |t| -1.2 * (-200. * t).exp_m1());
    compare(&a, 501, 1, 1e-8, |t| 12. * (-200. * t).exp());
}
#[test]
fn rlc_full_curve() {
    let a = run(RLC);
    let w = 960000_f64.sqrt();
    compare(&a, 3001, 0, 1e-8, |t| {
        5. * (1. - (-200. * t).exp() * ((w * t).cos() + 200. / w * (w * t).sin()))
    });
    compare(&a, 3001, 1, 1e-9, |t| {
        500. / w * (-200. * t).exp() * (w * t).sin()
    });
}
#[test]
fn coupled_order_independent() {
    let a = run(RLC);
    let b = run(&RLC.replace(
        "rate I = VL / L\nrate Vc = I / C",
        "rate Vc = I / C\nrate I = VL / L",
    ));
    assert_eq!(a.traces[0].values, b.traces[0].values);
}
#[test]
fn fourth_order() {
    fn error(n: usize) -> f64 {
        let code = RC.replace("1e-5 500", &format!("{} {n}", 0.001 / n as f64));
        let x = run(code.split("check").next().unwrap());
        (x.traces[0].values[n] - 5. * (1. - (-1_f64).exp())).abs()
    }
    let ratio = error(16) / error(32);
    println!("step-halving ratio {ratio}");
    assert!((15.0..17.5).contains(&ratio));
}
#[test]
fn nonautonomous_and_precedence() {
    let a = run(
        "ruat 1\nstep 0.01 100\nstate x 0 s\nuse R R1k\nuse C C1u\nrate x = 2 * t / (R*C) - 2 + 3e0\ntrace x s",
    );
    assert!((a.traces[0].values[100] - 1001.).abs() < 1e-9);
    assert_eq!(a.status(), "unchecked");
}
#[test]
fn new_references_required_after_part_change() {
    let db = Catalog::parse(&format!("{DATA}R2k\t2000\tohm\tfixture\n")).unwrap();
    let m = Model::parse(&db, &RC.replace("R1k", "R2k")).unwrap();
    assert_eq!(m.run().unwrap().status(), "fail");
}
