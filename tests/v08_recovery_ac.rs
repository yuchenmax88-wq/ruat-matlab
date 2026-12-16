use ruat::physics::{Physics, PhysicsRun};

const BRIDGE: &str = "ruat-physics 1
time 0.000025 s 0.040003 s
ground G
node S
node A
node B
voltage-sine Drive S G 0.25 V 1 V 50 Hz -60 deg
resistor R1 S A 2 ohm
resistor R2 A G 6 ohm
resistor R3 S B 4 ohm
resistor R4 B G 4 ohm
resistor R5 A B 3 ohm
";
const RESONANCE: &str = "ruat-physics 1
time 0.000005 s 0.018003 s
ground G
node S
node A
node B
voltage-sine Drive S G 0 V 2 V 1000 rad/s 0 rad
resistor R S A 4 ohm
inductor L A B 0.01 H 0 A
capacitor C B G 0.0001 F -5 V
";
fn run(text: &str) -> PhysicsRun {
    Physics::parse(text).unwrap().simulate().unwrap()
}
fn err(text: &str) -> String {
    Physics::parse(text).and_then(|p| p.simulate()).unwrap_err()
}
fn trace<'a>(p: &'a PhysicsRun, n: &str) -> &'a [f64] {
    p.waves.signal(n).unwrap().values()
}
fn near(x: f64, y: f64, atol: f64) {
    assert!((x - y).abs() <= atol, "{x} vs {y}, allowed {atol}");
}

#[test]
fn bridge_exports_real_source_and_integrates_signed_power_across_substages() {
    let a = run(BRIDGE);
    assert_eq!(
        a.waves.csv().lines().next(),
        Some("time_s,Vs_V,Is_A,E_source_J,E_resistor_J,E_balance_J")
    );
    assert_eq!(a.waves.time().len(), 1602);
    assert_eq!(a.waves.time().last().copied(), Some(0.040003));
    assert!(a.json().contains(r#""variant":"resistive_ac""#));
    assert!(
        a.json()
            .contains(r#""source":"Drive","offset_v":0.25,"peak_amplitude_v":1,"frequency_hz":50"#)
    );
    let f = std::f64::consts::TAU * 50.;
    let phi = -std::f64::consts::FRAC_PI_3;
    let g = 27. / 104.;
    for (i, &time) in a.waves.time().iter().enumerate() {
        let z = f * time + phi;
        let v = 0.25 + z.sin();
        let integral = g
            * (0.25 * 0.25 * time + 0.5 * (phi.cos() - z.cos()) / f + time / 2.
                - ((2. * z).sin() - (2. * phi).sin()) / (4. * f));
        near(trace(&a, "Vs")[i], v, 2e-13);
        near(trace(&a, "Is")[i], -g * v, 2e-13);
        near(trace(&a, "E_source")[i], integral, 1e-10);
        near(trace(&a, "E_resistor")[i], integral, 1e-10);
        near(trace(&a, "E_balance")[i], 0., 1e-12);
    }
}

#[test]
fn explicit_hz_radians_and_reversed_source_keep_the_physical_network() {
    let a = run(BRIDGE);
    let prefixed = run(&BRIDGE.replace("50 Hz -60 deg", "0.05 kHz -1.0471975511965976 rad"));
    let radial = run(&BRIDGE.replace(
        "50 Hz -60 deg",
        "314.1592653589793 rad/s -1.0471975511965976 rad",
    ));
    let reversed = run(&BRIDGE.replace(
        "Drive S G 0.25 V 1 V 50 Hz -60 deg",
        "Drive G S -0.25 V 1 V 50 Hz 120 deg",
    ));
    for n in ["Vs", "Is", "E_source", "E_resistor", "E_balance"] {
        let sign = if matches!(n, "Vs" | "Is") { -1. } else { 1. };
        for (i, &v) in trace(&a, n).iter().enumerate() {
            near(trace(&prefixed, n)[i], v, 1e-12);
            near(trace(&radial, n)[i], v, 1e-12);
            near(trace(&reversed, n)[i], sign * v, 1e-12);
        }
    }
}

#[test]
fn resonant_series_supports_actual_steady_and_lossless_time_domain() {
    let a = run(RESONANCE);
    assert_eq!(a.waves.time().len(), 3602);
    assert!(a.json().contains(r#""variant":"dynamic_rlc_ac""#));
    for (i, &t) in a.waves.time().iter().enumerate() {
        let phase = 1000. * t;
        near(trace(&a, "Vc")[i], -5. * phase.cos(), 1e-8);
        near(trace(&a, "IL")[i], 0.5 * phase.sin(), 1e-9);
    }
    let no_r = RESONANCE
        .replace("0.000005 s 0.018003 s", "2.5e-06 s 0.0125 s")
        .replace("node A\n", "")
        .replace("resistor R S A 4 ohm\n", "")
        .replace("inductor L A B", "inductor L S B")
        .replace("0 V 2 V", "0 V 1 V")
        .replace("0.0001 F -5 V", "0.0001 F 0 V");
    let b = run(&no_r);
    assert_eq!(b.waves.time().len(), 5001);
    assert_eq!(b.waves.time().last().copied(), Some(0.0125));
    for (i, &t) in b.waves.time().iter().enumerate() {
        let z = 1000. * t;
        near(trace(&b, "Vc")[i], 0.5 * (z.sin() - z * z.cos()), 1e-8);
        near(trace(&b, "IL")[i], 0.05 * z * z.sin(), 1e-9);
        near(trace(&b, "E_resistor")[i], 0., 0.);
    }
}

#[test]
fn invalid_excitation_and_prescribed_storage_do_not_create_a_model() {
    for (bad, reason) in [
        (BRIDGE.replace(" 1 V 50 Hz", " 0 V 50 Hz"), "P_AC_RANGE"),
        (BRIDGE.replace("50 Hz", "1200000 Hz"), "P_AC_RANGE"),
        (BRIDGE.replace("-60 deg", "-361 deg"), "P_AC_RANGE"),
        (BRIDGE.replace("50 Hz", "50 1/s"), "P_UNIT"),
        (BRIDGE.replace("50 Hz", "50 Hz*s/s"), "P_UNIT"),
        (BRIDGE.replace("-60 deg", "-60 Hz"), "P_UNIT"),
        (BRIDGE.replace("0.000025 s", "0.0025 s"), "P_AC_STEP"),
        (format!("{BRIDGE}voltage Other A G 1 V\n"), "P_AC_SOURCE"),
        (
            format!("{BRIDGE}voltage-sine Other A G 0 V 1 V 10 Hz 0 rad\n"),
            "P_AC_SOURCE",
        ),
        (
            format!("{BRIDGE}capacitor C B G 0.0001 F 0 V\n"),
            "P_AC_TOPOLOGY",
        ),
        (
            format!("{BRIDGE}inductor L B G 0.01 H 0 A\n"),
            "P_AC_TOPOLOGY",
        ),
    ] {
        let message = err(&bad);
        assert!(message.contains(reason), "{message:?} vs {reason:?}");
    }
    let clamp = "ruat-physics 1
time 0.000005 s 0.005 s
ground G
node S
voltage-sine Drive S G 0 V 2 V 1000 rad/s 30 deg
capacitor C S G 0.0001 F 1 V
inductor L S G 0.01 H 0 A
";
    assert!(err(clamp).contains("P_CAP_CONSTRAINT C"));
    assert!(err(&clamp.replace("0.0001 F 1 V", "0.0001 F 0 V")).contains("P_INITIAL C"));
}
