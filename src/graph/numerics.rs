use super::*;
use crate::{control::Stability, ode};

fn error(method: Solver, n: usize) -> f64 {
    let t: Vec<_> = (0..=n).map(|i| i as f64 / n as f64).collect();
    let x = ode::solve(method, &t, &[1.], |_, x| Ok(vec![-x[0]])).unwrap();
    (x[n][0] - (-1_f64).exp()).abs()
}

#[test]
fn observed_orders_match_the_analytic_decay() {
    for (method, order) in [
        (Solver::Euler, 1.),
        (Solver::Rk2, 2.),
        (Solver::Rk4, 4.),
        (Solver::Backward, 1.),
        (Solver::Bdf2, 2.),
    ] {
        let coarse = error(method, 16);
        let fine = error(method, 32);
        let measured = (coarse / fine).log2();
        assert!(
            (measured - order).abs() < 0.1,
            "{method:?}: {coarse} {fine}, order {measured}"
        );
    }
    let adaptive = |abs| Solver::Rk45 {
        abs,
        rel: abs,
        min: 1e-8,
        max: 1.,
    };
    let loose = error(adaptive(1e-3), 1);
    let tight = error(adaptive(1e-10), 1);
    assert!(tight < loose && tight < 1e-10);
    for method in [Solver::Discrete, adaptive(-1.), adaptive(0.)] {
        assert!(ode::solve(method, &[0., 1.], &[0.], |_, _| Ok(vec![0.])).is_err());
    }
    assert!(ode::solve(Solver::Rk4, &[0., 0.], &[1.], |_, _| Ok(vec![1.])).is_err());
    assert!(ode::solve(Solver::Euler, &[0., 1.], &[1.], |_, _| Ok(vec![])).is_err());
}

#[test]
fn stiff_decay_and_singular_corrector_report() {
    for m in [Solver::Backward, Solver::Bdf2] {
        let x = ode::solve(m, &[0., 0.1, 0.2, 0.3], &[1.], |_, x| {
            Ok(vec![-1000. * x[0]])
        })
        .unwrap();
        assert!((x[1][0] - 1. / 101.).abs() < 1e-12);
        assert!(x[3][0].abs() < 1e-3);
        let e = ode::solve(m, &[0., 1.], &[1.], |_, x| Ok(x.to_vec())).unwrap_err();
        assert!(e.contains("t=0 h=1") && e.contains("Newton"), "{e}");
    }
    let g = include_str!("../../projects/rc.graph");
    for method in [
        "euler",
        "rk2",
        "rk4",
        "backward",
        "bdf2",
        "rk45 1e-11 1e-9 1e-9 .001",
    ] {
        let r = Graph::parse(&g.replace("rk4", method))
            .unwrap()
            .run()
            .unwrap();
        let v = r.waves.signal("Vc").unwrap().values()[500];
        assert!(
            (v - 5. * (1. - (-5_f64).exp())).abs() < 0.002,
            "{method}: {v}"
        );
    }
}

#[test]
fn index_one_rc_residual_rejects_conflicting_initial_current() {
    let residual =
        |_: f64, x: &[f64], d: &[f64]| Ok(vec![1e-6 * d[0] - x[1], x[0] + 1000. * x[1] - 5.]);
    let y = [0., 0.005];
    ode::consistent(&residual(0., &y, &[5000., 0.]).unwrap(), 1e-12).unwrap();
    assert!(ode::consistent(&residual(0., &[0., 0.], &[0., 0.]).unwrap(), 1e-12).is_err());
    let answer = ode::backward_residual(0., &y, 0.001, residual).unwrap();
    assert!((answer[0] - 2.5).abs() < 1e-8 && (answer[1] - 0.0025).abs() < 1e-11);
}

#[test]
fn first_order_interconnection_impulse_and_bode() {
    let plant = Transfer::new(vec![1.], vec![1., 1.]).unwrap();
    let gain = Transfer::new(vec![2.], vec![1.]).unwrap();
    let unity = Transfer::new(vec![1.], vec![1.]).unwrap();
    let open = plant.series(&gain).unwrap();
    let closed = open.feedback(&unity).unwrap();
    assert_eq!(closed.poles().unwrap()[0].re, -3.);
    let ss = closed.state_space().unwrap();
    let times: Vec<_> = (0..=1000).map(|i| i as f64 * 0.01).collect();
    let y = ss.step(&times, Solver::Rk4).unwrap();
    let h = ss.impulse(&times, Solver::Rk4).unwrap();
    for (i, t) in times.iter().enumerate() {
        let e = (-3. * t).exp();
        assert!((y[i] - 2. / 3. * (1. - e)).abs() < 1e-8);
        assert!((h[i] - 2. * e).abs() < 1e-8);
    }
    assert!((1. - y[1000] - 1. / 3.).abs() < 1e-10);
    let b = plant.bode(&[1.]).unwrap()[0];
    assert!((b.db + 3.010299956639812).abs() < 1e-12);
    assert_eq!(b.phase_deg, -45.);
    assert_eq!(b.response.re, 0.5);
    assert_eq!(b.response.im, -0.5);
    assert!(
        gain.state_space()
            .unwrap()
            .impulse(&times, Solver::Rk4)
            .is_err()
    );
    assert!(plant.frequency(-1.).is_err());
    let neg = Transfer::new(vec![-1.], vec![1.]).unwrap();
    assert!(unity.feedback(&neg).is_err());
    assert!(Transfer::new(vec![1.], vec![0.]).is_err());
}

#[test]
fn second_order_peak_and_poles() {
    let h = Transfer::new(vec![4.], vec![1., 2., 4.]).unwrap();
    assert_eq!(h.stability(1e-9).unwrap(), Stability::Stable);
    for p in h.poles().unwrap() {
        assert_eq!(p.re, -1.);
        assert!((p.im.abs() - 3_f64.sqrt()).abs() < 1e-12);
    }
    let tp = std::f64::consts::PI / 3_f64.sqrt();
    let t: Vec<_> = (0..=1000).map(|i| i as f64 * tp / 1000.).collect();
    let y = h.state_space().unwrap().step(&t, Solver::Rk4).unwrap();
    assert!((y[1000] - 1. - (-tp).exp()).abs() < 1e-10);
    for (p, s) in [
        (vec![1., -1.], Stability::Unstable),
        (vec![1., 0., 4.], Stability::Boundary),
        (vec![1., 6., 11., 6.], Stability::Stable),
    ] {
        let f = Transfer::new(vec![1., 2.], p).unwrap();
        assert_eq!(f.zeros().unwrap()[0].re, -2.);
        assert_eq!(f.stability(1e-9).unwrap(), s);
    }
}

#[test]
fn pid_filter_and_anti_windup_allow_recovery() {
    for (ki, kd) in [(0., 0.), (1., 0.), (0., 0.5), (1., 0.5)] {
        let pid = Pid::new(1., ki, kd, 0.2, -1., 1.).unwrap();
        let mut x = [0.; 2];
        for _ in 0..40 {
            let (u, next) = pid.sample(2., x, 0.1).unwrap();
            assert_eq!(u, 1.);
            assert_eq!(next[0], 0.);
            x = next;
        }
        for _ in 0..40 {
            x = pid.sample(0., x, 0.1).unwrap().1;
        }
        assert!(pid.evaluate(0., x).unwrap().0.abs() < 1e-7);
        let (_, derivative) = pid.evaluate(-0.25, [1.5, 0.]).unwrap();
        assert_eq!(derivative[0], -0.25 * ki);
        assert!(pid.sample(0., x, -1.).is_err());
    }
}
#[test]
fn exact_zero_at_output_endpoint_is_not_missed() {
    for (start, slope, dir) in [
        ("-1", "1", "rising"),
        ("1", "-1", "falling"),
        ("-1e-22", "1e-22", "rising"),
    ] {
        let g = format!(
            "ruat-graph 1
time 1 2
block u constant V/s {slope}
block x integrator V {start}
block y scope V
wire u x
wire x y
event edge x {dir} 0 {start}"
        );
        let r = Graph::parse(&g).unwrap().run().unwrap();
        assert_eq!(r.events.len(), 2);
        assert_eq!(r.waves.time(), [0., 1., 2.]);
        assert_eq!(
            r.waves.signal("y").unwrap().values(),
            [start.parse::<f64>().unwrap(); 3]
        );
        let short = g.replace("time 1 2", "time 1 0.999999");
        assert!(
            Graph::parse(&short)
                .unwrap()
                .run()
                .unwrap()
                .events
                .is_empty()
        );
    }
}
