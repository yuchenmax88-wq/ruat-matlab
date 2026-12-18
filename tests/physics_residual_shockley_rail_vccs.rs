use ruat::physics::{Physics, PhysicsRun};
use std::{fs, process::Command, time::SystemTime};

const SELECTOR: &str = "analysis residual-be-sparse-rail-vccs";
const CONTROL: &str = "voltage-controlled-current Pump A B P N .03125 S\n";
const DECK: &str = "ruat-physics 1
analysis residual-be-sparse-rail-vccs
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
voltage-controlled-current Pump A B P N .03125 S
";

fn solve(deck: &str) -> PhysicsRun {
    Physics::parse(deck).and_then(|p| p.simulate()).unwrap()
}

fn at(run: &PhysicsRun, name: &str, sample: usize) -> f64 {
    run.waves.signal(name).unwrap().values()[sample]
}

fn near(actual: f64, wanted: f64) {
    assert!(
        (actual - wanted).abs() <= 2e-12 + 2e-10 * wanted.abs(),
        "{actual:.17e} versus {wanted:.17e}"
    );
}

fn check_original_work(run: &PhysicsRun, start: f64) {
    let steps = [0., 0.125, 0.125, 0.09375];
    let jc = 1. / 32.;
    let mut old = start;
    let mut fixed = 0.;
    let mut controlled = 0.;
    let mut heat = 0.;
    let mut diode = 0.;
    let mut numerical = 0.;
    for (i, h) in steps.into_iter().enumerate() {
        let v = at(run, "Vc", i);
        let ic = at(run, "Ic", i);
        let id = at(run, "Id", i);
        let jr = (1. - v) / 4.;
        near(at(run, "Vd", i), v);
        near(at(run, "step", i), h);
        near(v - old, h / 0.03125 * ic);
        near(id, 2.5e-10 * (v / 0.025).exp_m1());
        near(ic + id + jc, jr);
        fixed += h * jr;
        controlled -= h * v * jc;
        heat += h * 4. * jr * jr;
        diode += h * v * id;
        numerical += 0.5 * 0.03125 * (v - old).powi(2);
        let stored = 0.5 * 0.03125 * v * v;
        near(at(run, "E_source_delivered", i), fixed);
        near(at(run, "E_controlled_delivered", i), controlled);
        near(at(run, "E_resistor", i), heat);
        near(at(run, "E_diode", i), diode);
        near(at(run, "E_capacitor", i), stored);
        near(at(run, "E_BE_numerical_dissipation", i), numerical);
        near(at(run, "E_balance", i), 0.);
        near(
            0.5 * 0.03125 * start * start + fixed + controlled - heat - diode - stored - numerical,
            0.,
        );
        old = v;
    }
    let rows = run
        .audit_csv()
        .lines()
        .map(|line| line.split(',').collect::<Vec<_>>())
        .filter(|fields| fields[1] == "branch" && fields[2] == "Pump")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 4);
    for (i, fields) in rows.into_iter().enumerate() {
        assert_eq!(&fields[3..5], &["A", "B"]);
        let voltage: f64 = fields[5].parse().unwrap();
        let current: f64 = fields[6].parse().unwrap();
        let power: f64 = fields[7].parse().unwrap();
        near(voltage, at(run, "Vc", i));
        near(current, jc);
        near(power, voltage * current);
    }
}

#[test]
fn uses_opt_in_sparse_route_and_separate_signed_work() {
    let run = solve(DECK);
    assert_eq!(run.waves.time(), &[0., 0.125, 0.25, 0.34375]);
    assert_eq!(run.audit_csv().lines().count(), 49);
    let json = run.json();
    assert!(json.contains(r#""variant":"mixed_shockley_sparse_rail_vccs_residual_be""#));
    assert!(json.contains(r#""kind":"terminal_residual_be_shockley_sparse_pivoted_newton""#));
    assert!(json.contains(r#""sparse_solves":"#));
    assert!(json.contains(r#""unknowns":7"#));
    assert!(json.contains(r#""final_controlled_energy_j":-"#));
    near(at(&run, "Vc", 0), 0.);
    near(at(&run, "Ic", 0), 0.21875);
    assert!(at(&run, "E_controlled_delivered", 1) < 0.);
    check_original_work(&run, 0.);
}

#[test]
fn controller_can_deliver_as_well_as_absorb_work() {
    let run = solve(&DECK.replace(".03125 F 0 V", ".03125 F -1 V"));
    near(at(&run, "Vc", 0), -1.);
    near(at(&run, "E_capacitor", 0), 0.015625);
    assert!(at(&run, "Vc", 1) < 0.);
    assert!(at(&run, "Vc", 2) > 0.);
    let first = at(&run, "E_controlled_delivered", 1);
    let second = at(&run, "E_controlled_delivered", 2);
    assert!(first > 0. && second < first);
    check_original_work(&run, -1.);
}

#[test]
fn rejects_route_aliasing_other_control_types_and_extra_devices() {
    for (deck, label) in [
        (DECK.replace(CONTROL, ""), "P_STAMP_DIODE_TOPOLOGY"),
        (
            DECK.replace("diode D A B 2.5e-10 A .025 V\n", ""),
            "P_STAMP_DIODE_TOPOLOGY",
        ),
        (
            DECK.replace("Pump A B P N", "Pump A B N P"),
            "P_STAMP_DIODE_TOPOLOGY Pump",
        ),
        (
            DECK.replace("Pump A B P N", "Pump A B P A"),
            "P_STAMP_DIODE_TOPOLOGY Pump",
        ),
        (
            DECK.replace("Pump A B P N", "Pump B A P N"),
            "P_STAMP_DIODE_TOPOLOGY Pump",
        ),
        (
            DECK.replace("Cap A B", "Cap B A"),
            "P_STAMP_DIODE_TOPOLOGY Pump",
        ),
        (DECK.replace("Pump A B P N", "Pump A B U N"), "P_PORT Pump"),
        (
            DECK.replace(
                CONTROL,
                "voltage-controlled-voltage Pump A B P N .03125 1\n",
            ),
            "P_STAMP_DIODE_TOPOLOGY Pump",
        ),
        (
            format!("{DECK}voltage-controlled-current Extra A B P N .03125 S\n"),
            "P_STAMP_DIODE_TOPOLOGY",
        ),
        (
            DECK.replace("Pump A B P N .03125 S", "Pump A B P N -.03125 S"),
            "P_STAMP_DIODE_RANGE Pump",
        ),
        (
            DECK.replace("Pump A B P N .03125 S", "Pump A B P N .25 S"),
            "P_STAMP_DIODE_RANGE Pump",
        ),
        (
            DECK.replace("Pump A B P N .03125 S", "Pump A B P N .000125 S"),
            "P_STAMP_DIODE_RANGE Pump",
        ),
        (
            DECK.replace("P GND 2 V", "P GND 1.00048828125 V"),
            "P_STAMP_DIODE_RANGE Pump",
        ),
        (
            format!("{DECK}current-sensor Meter A B\n"),
            "P_STAMP_DIODE_TOPOLOGY Meter",
        ),
        (
            DECK.replace(SELECTOR, "analysis residual-be-sparse"),
            "P_STAMP_DIODE_TOPOLOGY residual-be-sparse",
        ),
        (
            DECK.replace(SELECTOR, "analysis residual-be"),
            "P_STAMP_TOPOLOGY D",
        ),
    ] {
        let error = Physics::parse(&deck).unwrap_err();
        assert!(error.contains(label), "{label}: {error}");
    }
}

#[test]
fn authored_t0_domain_is_guarded_and_post_t0_refusal_has_no_output() {
    let bad_hold = DECK.replace(".03125 F 0 V", ".03125 F -6 V");
    let error = Physics::parse(&bad_hold)
        .and_then(|p| p.simulate())
        .unwrap_err();
    assert!(error.contains("P_STAMP_DIODE_DOMAIN D t0"), "{error}");

    let dir = std::env::temp_dir().join(format!(
        "ruat-shockley-sparse-rail-vccs-{}-{}",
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
    assert!(!text.contains("no root"), "{text}");
    assert!(!output.exists());
    assert_eq!(fs::read(&source).unwrap(), authored.as_bytes());
    fs::remove_file(source).unwrap();
    fs::remove_dir(dir).unwrap();
}
