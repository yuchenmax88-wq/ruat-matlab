use ruat::physics::{Physics, PhysicsRun};
use std::{fs, process::Command, time::SystemTime};

const DECK: &str = "ruat-physics 1
analysis residual-be-sparse
time .125 s .34375 s
ground GND
node P
node B
node N
node A
voltage Upper P GND 2 V
voltage Lower N GND 1 V
resistor RA P A 1 ohm
resistor RB B N 3 ohm
capacitor Cap A B .03125 F 0 V
diode D A B 2.5e-10 A .025 V
";

fn solve(deck: &str) -> PhysicsRun {
    Physics::parse(deck).and_then(|p| p.simulate()).unwrap()
}

fn sample(run: &PhysicsRun, name: &str, at: usize) -> f64 {
    run.waves.signal(name).unwrap().values()[at]
}

fn near(actual: f64, wanted: f64) {
    let delta = (actual - wanted).abs();
    assert!(
        delta <= 2e-12 + 2e-10 * wanted.abs(),
        "{actual:.17e} versus {wanted:.17e}"
    );
}

#[test]
fn sparse_pilot_has_separate_live_route_and_points_on_the_original_be_ledger() {
    let s = solve(DECK);
    assert_eq!(s.waves.time(), &[0., 0.125, 0.25, 0.34375]);
    assert!(
        s.json()
            .contains(r#""variant":"mixed_shockley_sparse_residual_be""#)
    );
    assert!(
        s.json()
            .contains(r#""kind":"terminal_residual_be_shockley_sparse_pivoted_newton""#)
    );
    assert!(s.json().contains(r#""sparse_solves":"#));
    assert_eq!(s.audit_csv().lines().count(), 45);
    let want_v = [
        0.,
        0.4568395550145378,
        0.4986440381879659,
        0.5005928873956853,
    ];
    let steps = [0., 0.125, 0.125, 0.09375];
    let mut old = 0.;
    let mut be_dissipation = 0.;
    let mut source = 0.;
    let mut heat = 0.;
    let mut diode = 0.;
    for (i, (v_ref, h)) in want_v.into_iter().zip(steps).enumerate() {
        let v = sample(&s, "Vc", i);
        let ic = sample(&s, "Ic", i);
        let id = sample(&s, "Id", i);
        near(v, v_ref);
        near(sample(&s, "Vd", i), v);
        near(sample(&s, "step", i), h);
        near(v - old, h / 0.03125 * ic);
        near(id, 2.5e-10 * (v / 0.025).exp_m1());
        let j = (1. - v) / 4.;
        near(ic + id, j);
        source += h * j;
        heat += h * 4. * j * j;
        diode += h * v * id;
        be_dissipation += 0.5 * 0.03125 * (v - old).powi(2);
        near(sample(&s, "E_source_delivered", i), source);
        near(sample(&s, "E_resistor", i), heat);
        near(sample(&s, "E_diode", i), diode);
        near(sample(&s, "E_capacitor", i), 0.5 * 0.03125 * v * v);
        near(sample(&s, "E_BE_numerical_dissipation", i), be_dissipation);
        near(sample(&s, "E_balance", i), 0.);
        old = v;
    }
    near(sample(&s, "Ic", 0), 0.25);
    let d = solve(&DECK.replace("analysis residual-be-sparse", "analysis residual-be"));
    assert!(
        d.json()
            .contains(r#""kind":"terminal_residual_be_shockley_newton""#)
    );
    assert!(!d.json().contains("sparse_solves"));
}

#[test]
fn pilot_refuses_extra_devices_missing_diode_and_bad_domain() {
    for deck in [
        DECK.lines()
            .filter(|s| !s.starts_with("diode "))
            .collect::<Vec<_>>()
            .join("\n"),
        format!("{DECK}voltage-controlled-current Pump B N A GND .25 S\n"),
        format!("{DECK}current-sensor Meter A B\n"),
    ] {
        let err = Physics::parse(&deck).unwrap_err();
        assert!(err.contains("P_STAMP_DIODE_TOPOLOGY"), "{err}");
    }
    let outside = DECK
        .replace("P GND 2 V", "P GND 24 V")
        .replace("2.5e-10 A .025 V", "1e-18 A .005 V");
    let err = Physics::parse(&outside)
        .and_then(|p| p.simulate())
        .unwrap_err();
    assert!(err.contains("P_STAMP_DIODE_DOMAIN D step 1"), "{err}");
}

#[test]
fn post_t0_refusal_does_not_publish_a_completed_directory() {
    let dir = std::env::temp_dir().join(format!(
        "ruat-shockley-sparse-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let source = dir.join("refuse.physics");
    let output = dir.join("new-output");
    let authored = DECK.replace(".025 V\n", ".025 V max-iterations 1\n");
    fs::write(&source, &authored).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .arg("physics")
        .arg(&source)
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2));
    assert!(run.stderr.is_empty());
    let text = String::from_utf8(run.stdout).unwrap();
    assert!(
        text.contains("P_STAMP_DIODE_CONVERGENCE D step 1"),
        "{text}"
    );
    assert!(!output.exists());
    assert_eq!(fs::read(&source).unwrap(), authored.as_bytes());
    fs::remove_file(source).unwrap();
    fs::remove_dir(dir).unwrap();
}
