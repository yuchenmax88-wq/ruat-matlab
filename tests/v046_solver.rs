use ruat::{
    graph::{Graph, GraphRun},
    ode,
};

fn run(s: &str) -> GraphRun {
    Graph::parse(&format!("ruat-graph 1\n{s}"))
        .unwrap()
        .run()
        .unwrap()
}
fn value(run: &GraphRun, name: &str, i: usize) -> f64 {
    run.waves.signal(name).unwrap().values()[i]
}
fn close(got: f64, want: f64, tolerance: f64) {
    assert!(
        (got - want).abs() <= tolerance,
        "got {got}, want {want}, tolerance {tolerance}"
    );
}
fn decay(dt: f64, end: f64, method: &str, x: f64, extra: &str) -> GraphRun {
    run(&format!(
        "time {dt} {end}
solver {method}
block x integrator V {x}
block rate gain V/s -1 1/s
block y scope V
wire x rate
wire rate x
wire x y
{extra}"
    ))
}

#[test]
fn implicit_solution_respects_nano_and_micro_scale() {
    for x in [1., 1e-9, 1e-22] {
        for h in [0.001_f64, 0.0001] {
            let n = (1. / h).round() as usize;
            let r = decay(h, 1., "backward", x, "");
            let analytic_discrete = (-(n as f64) * h.ln_1p()).exp();
            close(value(&r, "y", n) / x, analytic_discrete, 3e-10);
        }
    }
    for scale in [1., 1e-15, 1e-180, 1e150] {
        let x =
            ode::backward_residual(0., &[0.], 1., |_, x, _| Ok(vec![scale * (x[0] - 2.)])).unwrap();
        close(x[0], 2., 5e-13);
    }
    let x = ode::backward_residual(0., &[1., 1e-12], 1., |_, x, _| {
        Ok(vec![
            1e-100 * (x[0] - 2. - 1e12 * x[1]),
            1e100 * (x[1] - 1e-12),
        ])
    })
    .unwrap();
    close(x[0], 3., 5e-13);
    close(x[1], 1e-12, 5e-25);
}

#[test]
fn unrelated_clocks_do_not_change_bdf2_history() {
    let clean = decay(0.1, 1., "bdf2", 1., "");
    let mixed = decay(
        0.1,
        1.,
        "bdf2",
        1.,
        "block u constant V 0\nblock a hold V 0.1\nblock aux scope V\nwire u a\nwire a aux",
    );
    assert_eq!(mixed.ticks["a"].len(), 11);
    close(value(&clean, "y", 10), 0.3695487976074218, 2e-12);
    assert_eq!(
        clean.waves.signal("y").unwrap().values(),
        mixed.waves.signal("y").unwrap().values()
    );
}

#[test]
fn forcing_discontinuities_restart_bdf2() {
    let run = run("time .25 1
solver bdf2
block one step V/s .5 0 4
block d delay V/s .5 0
block x integrator V 0
block y scope V
wire one d
wire d x
wire x y");
    assert_eq!(run.ticks["d"].len(), 3);
    assert_eq!(run.waves.signal("y").unwrap().values(), [0.; 5]); // 4 appears only at final tick.
    let r = decay(0.25_f64, 1., "bdf2", 1., "event reset x falling .65 .5");
    assert_eq!(r.events.len(), 1);
    close(r.events[0].before, 0.65, 1e-13);
}

#[test]
fn directed_crossing_never_substitutes_state_proximity() {
    let input = "time 1 1
solver rk4
block x integrator V 1000
block rate constant V/s 1.2e-13
block y scope V
wire x y
wire rate x
event z x rising 1000.000000000001 0";
    let near = run(input);
    assert!(near.events.is_empty(), "{:?}", near.events);
    assert!(value(&near, "y", 1) < 1000.000000000001);
    let fall = run(&input
        .replace("1000", "-1000")
        .replace("1.2e-13", "-1.2e-13")
        .replace("rising", "falling"));
    assert!(fall.events.is_empty());
    for (x, s, d) in [
        (-1., 1., "rising"),
        (1., -1., "falling"),
        (-1e-22, 1e-22, "rising"),
    ] {
        let r = run(&format!(
            "time 1 2\nsolver rk4\nblock rate constant V/s {s}\nblock x integrator V {x}\nblock y scope V\nwire x y\nwire rate x\nevent z x {d} 0 {x}"
        ));
        assert_eq!(r.events.len(), 2);
        assert_eq!(r.waves.time(), [0., 1., 2.]);
    }
}

#[test]
fn rk45_event_cut_rechecks_embedded_error() {
    let r = run("time 1 1
solver rk45 1e-10 0 1e-10 1
block t ramp 1 1 0
block t4 power 1 1 4
block t5 power 1 1 5
block neg gain 1 -0.3345724907063366
block one constant 1 1
block f sum 1 +++
block k gain V/s 1 V/s
block yx integrator V 0
block x integrator V 0
block rise constant V/s 1
block y scope V
block clock scope V
wire t t4
wire t t5
wire t5 neg
wire one f
wire t4 f.1
wire neg f.2
wire f k
wire k yx
wire rise x
wire yx y
wire x clock
event edge x rising .5 0");
    assert_eq!(r.events.len(), 2);
    close(r.events[0].time, 0.5, 3e-14);
    close(value(&r, "y", 1), 0.5053787174721189, 1e-9);
    assert!(r.rejected > 0);
}

#[test]
fn bdf2_root_uses_one_continuous_interpolant() {
    let r = decay(1., 1.7, "bdf2", 1., "event edge x falling .325 0");
    assert_eq!(r.events.len(), 1);
    // Previous accepted .5 at t=1 and independent variable-step BDF2
    // recurrence at 1.7: ((1+r)^2 *.5 - r^2)/(1+2*r+.7*(1+r)).
    let r_ratio = 0.7;
    let end: f64 = ((1. + r_ratio) * (1. + r_ratio) * 0.5 - r_ratio * r_ratio)
        / (1. + 2. * r_ratio + 0.7 * (1. + r_ratio));
    let expected = 1. + 0.7 * (0.5 - 0.325) / (0.5 - end);
    close(r.events[0].before, 0.325, 2e-13);
    close(r.events[0].time, expected, 2e-12);
}

#[test]
fn relevant_hold_breaks_bdf2_history_once() {
    let r = run("time .25 1
solver bdf2
block stepSource step V/s .5 0 1
block sample hold V/s .5
block forcing sum V/s ++
block feedback gain V/s -1 1/s
block x integrator V 0
block y scope V
wire stepSource sample
wire sample forcing
wire feedback forcing.1
wire forcing x
wire x feedback
wire x y");
    assert_eq!(r.ticks["sample"].len(), 3);
    close(value(&r, "y", 2), 0., 0.);
    // The changed sampled forcing requires BE on the first interval:
    // x(.75)=.25/(1+.25). The next interval must return to BDF2.
    close(value(&r, "y", 3), 0.2, 1e-13);
    close(value(&r, "y", 4), (2. * 0.2 + 0.25) / 1.75, 1e-13);
}

#[test]
fn between_tick_source_is_hidden_by_sampled_hold() {
    let template = "time .1 .6
solver bdf2
block stepSource step V/s SWITCH 0 1
block sample hold V/s .2
block forcing sum V/s ++
block feedback gain V/s -1 1/s
block x integrator V 1
block y scope V
wire stepSource sample
wire sample forcing
wire feedback forcing.1
wire forcing x
wire x feedback
wire x y";
    let early = run(&template.replace("SWITCH", ".1"));
    let at_tick = run(&template.replace("SWITCH", ".2"));
    assert_eq!(
        early.waves.signal("y").unwrap().values(),
        at_tick.waves.signal("y").unwrap().values()
    );
    close(value(&early, "y", 2), 0.8238636363636364, 1e-13);
}
#[test]
fn snaps_then_merges_calendar() {
    let r = run("time 1 2
block a step V 0.999999999999997 0 1
block b step V 1.000000000000003 0 2
block s sum V ++
block h hold V 1
block y scope V
wire a s
wire b s.1
wire s h
wire h y");
    assert_eq!(r.waves.time(), [0., 1., 2.]);
    assert_eq!(r.ticks["h"], [0., 1., 2.]);
    assert_eq!(r.waves.signal("y").unwrap().values(), [0., 3., 3.]);
}

#[test]
fn provisional_overflow_can_retry_but_initial_error_cannot() {
    let input = "time 1 1
solver rk45 1e255 1e-6 1e-12 1
block x integrator V 1e295
block rate gain V/s -1000 1/s
block y scope V
wire x rate
wire rate x
wire x y";
    let r = run(input);
    let reference = run(&input.replace("1e-12 1", "1e-12 .01"));
    assert!(
        r.rejected > 0 && r.accepted > 100,
        "trial counters: {} / {}",
        r.rejected,
        r.accepted
    );
    assert!(value(&r, "y", 1).abs() < 1e256);
    assert!(value(&reference, "y", 1).abs() < 1e256);
    let invalid = input.replace("1e295", "1e307");
    let invalid = Graph::parse(&format!("ruat-graph 1\n{invalid}"))
        .unwrap()
        .run()
        .unwrap_err();
    assert!(
        invalid.contains("G_EVAL rate.0 t=0: non-finite output")
            && !invalid.contains("minimum step")
    );
    let min = input.replace("1e-12 1", "1 1");
    let min = Graph::parse(&format!("ruat-graph 1\n{min}"))
        .unwrap()
        .run()
        .unwrap_err();
    assert!(min.contains("minimum step") && min.contains("non-finite"));
}

#[test]
fn compensated_constant_slope_preserves_endpoint_crossings() {
    let input = "time 0.3333333333333333 2
solver rk4
block rate constant V/s 1
block state integrator V -1
block y scope V
wire rate state
wire state y
event e state rising 0 -1";
    let r = run(input);
    assert_eq!(
        r.events.iter().map(|e| e.time).collect::<Vec<_>>(),
        [1., 2.]
    );
    assert_eq!(r.waves.time().len(), 7);
    assert_eq!(value(&r, "y", 6), -1.);
    for step in ["1", "0.3333333333333333"] {
        let near = input
            .replace("time 0.3333333333333333 2", &format!("time {step} 1"))
            .replace(
                "rate constant V/s 1",
                "rate constant V/s 0.9999999999999998",
            );
        assert!(run(&near).events.is_empty());
    }
}
