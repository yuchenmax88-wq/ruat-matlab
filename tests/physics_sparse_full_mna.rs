use ruat::physics::{Physics, PhysicsRun};

const DECK: &str = "ruat-physics 1
analysis sparse-dc
time .125 s .34375 s
ground GND
node S
node X
node Y
node Z
voltage Drive S GND 1 V
resistor RA S X 2 ohm
current-sensor Meter X Y
resistor RB Y Z 2 ohm
current-controlled-voltage H Z GND Meter 1 ohm
";

fn result(deck: &str) -> Result<PhysicsRun, String> {
    Physics::parse(deck).and_then(|p| p.simulate())
}

fn near(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 5e-12 + 5e-10 * b.abs(),
        "{a:.17e} versus {b:.17e}"
    );
}

fn reading(result: &PhysicsRun, name: &str) -> (f64, f64, f64) {
    let row = result
        .audit_csv()
        .lines()
        .find_map(|line| {
            let words = line.split(',').collect::<Vec<_>>();
            (words.len() == 8 && words[1] == "branch" && words[2] == name).then_some(words)
        })
        .unwrap();
    (
        row[5].parse().unwrap(),
        row[6].parse().unwrap(),
        row[7].parse().unwrap(),
    )
}

#[test]
fn shared_sparse_mna_uses_true_sensed_current_and_separate_work() {
    let output = result(DECK).unwrap();
    assert_eq!(output.waves.time(), &[0., 0.125, 0.25, 0.34375]);
    let text = output.waves.csv();
    assert_eq!(
        text.lines().next().unwrap(),
        "time_s,P_source_delivered_W,P_controlled_delivered_W,P_resistor_W,P_balance_W,E_source_delivered_J,E_controlled_delivered_J,E_resistor_J,E_balance_J"
    );
    for diagnostic in [
        r#""kind":"terminal_sparse_pivoted_mna""#,
        r#""coordinates":7"#,
        r#""unscaled_nnz":17"#,
        r#""csr_logical_bytes":236"#,
        r#""control_sensor":"Meter""#,
    ] {
        assert!(output.json().contains(diagnostic), "{diagnostic}");
    }
    // Physical Kirchhoff law: 1 = 2I + 2I + 1I, not a resistor-only quotient.
    let i = 1. / 5.;
    let (v_h, i_h, p_h) = reading(&output, "H");
    let (v_m, i_m, p_m) = reading(&output, "Meter");
    let (v_d, i_d, p_d) = reading(&output, "Drive");
    near(v_h, i);
    near(i_h, i);
    near(p_h, i * i);
    near(v_m, 0.);
    near(i_m, i);
    near(p_m, 0.);
    near(v_d, 1.);
    near(i_d, -i);
    near(p_d, -i);
    near(
        output.waves.signal("E_source_delivered").unwrap().values()[3],
        0.34375 * i,
    );
    near(
        output
            .waves
            .signal("E_controlled_delivered")
            .unwrap()
            .values()[3],
        -0.34375 * i * i,
    );
    near(
        output.waves.signal("E_resistor").unwrap().values()[3],
        0.34375 * 4. * i * i,
    );
}

#[test]
fn reversing_the_real_meter_changes_its_sign_without_changing_ccvs_work() {
    let deck = DECK
        .replace("Meter X Y", "Meter Y X")
        .replace("Meter 1 ohm", "Meter -1 ohm");
    let baseline = result(DECK).unwrap();
    let reverse = result(&deck).unwrap();
    let (bv, bi, bp) = reading(&baseline, "H");
    let (rv, ri, rp) = reading(&reverse, "H");
    near(bv, rv);
    near(bi, ri);
    near(bp, rp);
    near(reading(&reverse, "Meter").1, -reading(&baseline, "Meter").1);
}

#[test]
fn exact_null_constraint_is_not_the_finite_unsafe_pivot() {
    let singular = DECK.replace("Meter 1 ohm", "Meter -4 ohm");
    let unforced = singular.replace("Drive S GND 1 V", "Drive S GND 0 V");
    assert_eq!(
        result(&unforced).unwrap_err(),
        "P_SPARSE_MNA_RANK compatible but non-unique exact stamped constraints"
    );
    assert_eq!(
        result(&singular).unwrap_err(),
        "P_SPARSE_MNA_RANK inconsistent exact stamped constraints"
    );
    let finite = DECK
        .replace("Meter 1 ohm", "Meter -3.9999999999999964 ohm")
        .replace("Drive S GND 1 V", "Drive S GND 3.552713678800501e-15 V");
    assert_eq!(
        result(&finite).unwrap_err(),
        "P_SPARSE_MNA_PIVOT current:Meter: unsafe numerical pivot"
    );
}

#[test]
fn canonical_typed_reference_and_meter_only_preserve_distinct_meanings() {
    let wrong = DECK.replace("H Z GND Meter 1", "H Z GND Drive 1");
    assert_eq!(
        result(&wrong).unwrap_err(),
        "P_SPARSE_MNA_REFERENCE H: controlling branch must be a named current-sensor"
    );
    let meter_only = DECK.replace("current-controlled-voltage H Z GND Meter 1 ohm\n", "");
    assert_eq!(
        result(&meter_only).unwrap_err(),
        "line 11: P_SPARSE_DC_TOPOLOGY Meter: sparse DC admits only fixed resistors and independent DC voltage sources"
    );
    let malformed = DECK
        .replace("current-sensor Meter X Y\n", "")
        .replace("Meter 1 ohm", "Meter 1 ohm extra");
    assert_eq!(
        result(&malformed).unwrap_err(),
        "line 12: P_SYNTAX invalid, repeated or unsupported DC physics statement"
    );
}
