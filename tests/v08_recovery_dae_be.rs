use ruat::physics::{Physics, PhysicsRun};

const RC: &str = "ruat-physics 1
analysis dae-be
time 0.25 s 0.625 s
ground G
node S
node A
voltage Drive S G 4 V
resistor R S A 2 ohm
capacitor C A G 2 F 1 V
";

const LC: &str = "ruat-physics 1
analysis dae-be
time 0.25 s 0.5 s
ground G
node A
capacitor C A G 1 F 1 V
inductor L A G 2 H -0.5 A
";

const HEADER: &str = "time_s,step_s,Vc_V,Ic_A,IL_A,VL_V,E_source_delivered_J,E_resistor_J,E_capacitor_J,E_inductor_J,E_BE_numerical_dissipation_J,E_balance_J";

fn run(deck: &str) -> PhysicsRun {
    Physics::parse(deck).unwrap().simulate().unwrap()
}

fn err(deck: &str) -> String {
    Physics::parse(deck).and_then(|p| p.simulate()).unwrap_err()
}

fn wave<'a>(r: &'a PhysicsRun, name: &str) -> &'a [f64] {
    r.waves.signal(name).unwrap().values()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 5e-12, "{a:.16e} vs {b:.16e}");
}

#[test]
fn rc_matches_discrete_recurrence_and_clips_the_real_endpoint() {
    let r = run(RC);
    assert_eq!(r.waves.csv().lines().next(), Some(HEADER));
    assert_eq!(r.waves.time(), &[0., 0.25, 0.5, 0.625]);
    assert_eq!(wave(&r, "step"), &[0., 0.25, 0.25, 0.125]);
    assert!(
        r.json()
            .contains(r#""initial_voltage_v":1,"initial_dVc_dt_v_per_s":0.75"#)
    );
    assert!(r.json().contains(r#""inductor":null"#));
    let mut predicted = 1.;
    let (mut source, mut loss, mut be) = (0., 0., 0.);
    for (k, &h) in wave(&r, "step").iter().enumerate() {
        let next = (predicted + h * 4. / 4.) / (1. + h / 4.);
        let current = (4. - next) / 2.;
        let delta = next - predicted;
        source += h * 4. * current;
        loss += h * 2. * current * current;
        be += delta * delta;
        near(wave(&r, "Vc")[k], next);
        near(wave(&r, "Ic")[k], current);
        near(wave(&r, "E_source_delivered")[k], source);
        near(wave(&r, "E_resistor")[k], loss);
        near(wave(&r, "E_BE_numerical_dissipation")[k], be);
        near(wave(&r, "E_balance")[k], 0.);
        predicted = next;
    }
    assert!(be > 0.);
}

#[test]
fn lossless_lc_has_no_fake_resistor_and_preserves_raw_t0_rates() {
    let r = run(LC);
    assert!(r.json().contains(r#""initial_dVc_dt_v_per_s":0.5"#));
    assert!(r.json().contains(r#""initial_dIL_dt_a_per_s":0.5"#));
    let (v, i) = (wave(&r, "Vc"), wave(&r, "IL"));
    let mut numerical = 0.;
    for (k, &h) in wave(&r, "step").iter().enumerate().skip(1) {
        near(v[k] - v[k - 1], -h * i[k]);
        near(i[k] - i[k - 1], h * v[k] / 2.);
        numerical += 0.5 * (v[k] - v[k - 1]).powi(2) + (i[k] - i[k - 1]).powi(2);
        near(wave(&r, "E_resistor")[k], 0.);
        near(wave(&r, "E_source_delivered")[k], 0.);
        near(wave(&r, "E_BE_numerical_dissipation")[k], numerical);
        near(
            wave(&r, "E_capacitor")[k] + wave(&r, "E_inductor")[k] + numerical,
            0.75,
        );
    }
    assert!(numerical > 0.);
    let zero = run(&LC.replace("0.5 s", "0 s"));
    assert_eq!(zero.waves.time(), &[0.]);
    assert_eq!(wave(&zero, "step"), &[0.]);
    near(wave(&zero, "Ic")[0], 0.5);
    near(wave(&zero, "VL")[0], 1.);
    assert!(
        zero.json()
            .contains(r#""steps":0,"nominal_step_s":0.25,"last_step_s":0"#)
    );
}

#[test]
fn structural_initial_diagnostics_distinguish_incompatibility_and_constraints() {
    let fixed = RC.replace("capacitor C A G 2 F 1 V", "capacitor C S G 2 F 4 V");
    assert_eq!(
        err(&fixed),
        "P_DAE_CONSTRAINT C: initial capacitor voltage is fixed by an ideal source path"
    );
    assert_eq!(
        err(&fixed.replace("2 F 4 V", "2 F 3 V")),
        "P_DAE_INITIAL C: authored capacitor voltage conflicts with the fixed source path"
    );
    let cut =
        "ruat-physics 1\nanalysis dae-be\ntime 1 s 0 s\nground G\nnode A\ninductor L A G 1 H 0 A\n";
    assert_eq!(
        err(cut),
        "P_DAE_CONSTRAINT L: initial inductor current has no independent return path"
    );
    assert_eq!(
        err(&cut.replace("1 H 0 A", "1 H -1 A")),
        "P_DAE_INITIAL L: nonzero initial inductor current has no independent return path"
    );
}

#[test]
fn legacy_is_still_explicitly_separate_and_tiny_partial_end_fails_closed() {
    let old = run(&RC.replace("analysis dae-be\n", ""));
    assert_ne!(old.waves.csv().lines().next(), Some(HEADER));
    assert!(
        err(&RC.replace("0.25 s 0.625 s", "1 s 1.0000000000000002 s"))
            .contains("P_DAE_STEP 2: interval is too small to certify on the binary64 time grid")
    );
    assert!(err(&format!("{RC}analysis dae-be\n")).contains("P_SYNTAX"));
    assert!(err(&RC.replace("analysis dae-be", "analysis dae-be extra")).contains("P_SYNTAX"));
    assert!(
        err(&RC.replace("0.25 s 0.625 s", "1 s 8193 s"))
            .contains("P_LIMIT backward Euler solve work budget exceeded")
    );
    assert_eq!(
        err(&format!("{RC}switch Sw S A open\n")),
        "P_DAE_TOPOLOGY Sw: backward Euler admits only fixed resistors, independent DC sources and capacitor/inductor branches"
    );
}
