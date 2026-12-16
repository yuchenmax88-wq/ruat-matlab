use ruat::physics::{Physics, PhysicsRun};

const CCCS: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node A
node X
voltage Drive S G 12 V
resistor Up S A 4 ohm
resistor Down A X 2 ohm
current-controlled-current F G A Meter 0.5 1
current-sensor Meter X G
";

const CCVS: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node Y
node X
voltage Drive S G 12 V
resistor Feed Y X 2 ohm
current-sensor Meter X G
current-controlled-voltage H S Y Meter -1 ohm
";

fn run(deck: &str) -> PhysicsRun {
    Physics::parse(deck).unwrap().simulate().unwrap()
}
fn err(deck: &str) -> String {
    Physics::parse(deck).and_then(|p| p.simulate()).unwrap_err()
}
fn branch(r: &PhysicsRun, tag: &str) -> [f64; 3] {
    let mut rows = r
        .audit_csv()
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>());
    let row = rows.find(|f| f[1] == "branch" && f[2] == tag).unwrap();
    [
        row[5].parse().unwrap(),
        row[6].parse().unwrap(),
        row[7].parse().unwrap(),
    ]
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-11, "{a:.16e} vs {b:.16e}");
}
fn physical(actual: [f64; 3], expected: [f64; 3]) {
    for (a, b) in actual.into_iter().zip(expected) {
        near(a, b);
    }
}

#[test]
fn current_output_reads_forward_named_meter_without_a_second_sensing_branch() {
    let r = run(CCCS);
    assert!(r.json().contains(r#""variant":"current_controlled_dc""#));
    assert!(r.json().contains(r#""F":{"kind":"cccs","control_sensor":"Meter","control_from":"X","control_to":"G","gain":0.5,"gain_unit":"1"}"#));
    // From KCL, (12 - V_A)/4 + g(V_A/2) = V_A/2.
    // For the authored g=.5, V_A=6, I_m=3 A and F delivers 9 W.
    physical(branch(&r, "Meter"), [0., 3., 0.]);
    physical(branch(&r, "F"), [-6., 1.5, -9.]);
    physical(branch(&r, "Drive"), [12., -1.5, -18.]);
    assert_eq!(r.waves.time().last().copied(), Some(0.325));
    for &p in r.waves.signal("P_source_delivered").unwrap().values() {
        near(p, 27.);
    }
    for &p in r.waves.signal("P_resistor").unwrap().values() {
        near(p, 27.);
    }
    near(
        *r.waves
            .signal("E_resistor")
            .unwrap()
            .values()
            .last()
            .unwrap(),
        27. * 0.325,
    );
    let reversed = run(&CCCS
        .replace("current-sensor Meter X G", "current-sensor Meter G X")
        .replace("Meter 0.5 1", "Meter -0.5 1"));
    physical(branch(&reversed, "Meter"), [0., -3., 0.]);
    physical(branch(&reversed, "F"), [-6., 1.5, -9.]);
    let off = run(&CCCS.replace("Meter 0.5 1", "Meter 0 1"));
    physical(branch(&off, "F"), [-4., 0., 0.]);
}

#[test]
fn voltage_output_is_a_real_constraint_and_old_voltage_control_can_share_the_solve() {
    let r = run(CCVS);
    // E = (2 + Rm) I_m, Rm=-1 Ω. Both active sources deliver work.
    physical(branch(&r, "Meter"), [0., 12., 0.]);
    physical(branch(&r, "H"), [-12., 12., -144.]);
    physical(branch(&r, "Drive"), [12., -12., -144.]);
    assert!(r.json().contains(r#""H":{"kind":"ccvs","control_sensor":"Meter","control_from":"X","control_to":"G","gain":-1,"gain_unit":"ohm"}"#));
    let mixed = run(&format!(
        "{CCVS}node O\nvoltage-controlled-voltage E O G S G 0.5 1\nresistor R O G 3 ohm\nvoltage-sensor Obs O G\n"
    ));
    physical(branch(&mixed, "H"), [-12., 12., -144.]);
    physical(branch(&mixed, "E"), [6., -2., -12.]);
    assert!(
        mixed
            .json()
            .contains(r#""Obs":{"kind":"voltage","from":"O","to":"G","unit":"V","value":6}"#)
    );
}

#[test]
fn exact_feedback_cycles_distinguish_non_unique_and_inconsistent() {
    for (deck, active) in [
        (
            CCCS.replace("Meter 0.5 1", "Meter 1.5 1"),
            "Drive, F, Meter",
        ),
        (
            CCVS.replace("Meter -1 ohm", "Meter -2 ohm"),
            "Drive, H, Meter",
        ),
    ] {
        assert_eq!(
            err(&deck),
            format!("P_CURRENT_CONTROL_RANK inconsistent constraints; active branches: {active}")
        );
        assert_eq!(
            err(&deck.replace("12 V", "0 V")),
            format!(
                "P_CURRENT_CONTROL_RANK compatible but non-unique constraints; active branches: {active}"
            )
        );
    }
}

#[test]
fn reference_kind_and_mixed_family_diagnostics_are_strict() {
    let drive = CCCS.replace("F G A Meter", "F G A Drive");
    assert_eq!(
        err(&drive),
        "P_CURRENT_CONTROL_REFERENCE F: Drive is not a declared current-sensor"
    );
    let sense = CCCS.replace("current-sensor Meter", "voltage-sensor Meter");
    assert_eq!(
        err(&sense),
        "P_CURRENT_CONTROL_REFERENCE F: Meter is not a declared current-sensor"
    );
    assert_eq!(
        err(&format!("{drive}switch Open A G open\n")),
        "P_CURRENT_CONTROL_TOPOLOGY Open: current-controlled DC does not admit switches"
    );
    assert_eq!(
        err(&format!("{CCCS}diode D A G 1e-12 A 0.026 V\n")),
        "P_DIODE_TOPOLOGY F: diode DC does not admit controlled sources"
    );
    assert_eq!(
        err(&format!("{CCCS}capacitor C A G 1 uF 0 V\n")),
        "P_CURRENT_CONTROL_TOPOLOGY C: current-controlled DC requires fixed resistive DC without storage or sinusoidal sources"
    );
    assert!(
        err(&CCVS.replace("-1 ohm", "-1 V/A")).contains(
            "P_UNIT H: use literal 1 for current gain or literal ohm for transresistance"
        )
    );
    assert!(err(&CCVS.replace("-1 ohm", "NaN ohm")).contains("P_NUMERIC"));
    assert!(err(&CCVS.replace("Meter -1 ohm", "X G -1 ohm")).contains("P_SYNTAX"));
    let floating = CCCS
        .replace("F G A Meter", "F G Orphan Meter")
        .replace("node X\n", "node X\nnode Orphan\n");
    assert_eq!(
        err(&floating),
        "P_FLOATING no voltage reference path to G: Orphan"
    );
}
