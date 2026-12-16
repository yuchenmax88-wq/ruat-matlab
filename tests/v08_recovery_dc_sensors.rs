use ruat::physics::{Physics, PhysicsRun};
use std::fmt::Write as _;

const SERIES: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node A
node B
voltage Drive S G 12 V
resistor Feed S A 2 ohm
resistor Load B G 4 ohm
current-sensor Meter A B
voltage-sensor Gap A B
voltage-sensor Out B G
";
const PURE_R: &str = "ruat-physics 1
time 0.1 s 0 s
ground G
node A
resistor Load A G 4 ohm
";
const HEADER: &str = "time_s,P_source_delivered_W,P_resistor_W,P_balance_W,E_source_delivered_J,E_resistor_J,E_balance_J";

fn run(text: &str) -> PhysicsRun {
    Physics::parse(text).unwrap().simulate().unwrap()
}

fn error(text: &str) -> String {
    Physics::parse(text).and_then(|p| p.simulate()).unwrap_err()
}

fn near(value: f64, target: f64) {
    assert!((value - target).abs() <= 2e-12, "{value} vs {target}");
}

fn data<'a>(r: &'a PhysicsRun, kind: &str, label: &str) -> Vec<&'a str> {
    r.audit_csv()
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .find(|r| r[1] == kind && r[2] == label)
        .unwrap()
}

#[test]
fn series_meter_has_true_current_but_voltage_observer_does_not_conduct() {
    let run_a = run(SERIES);
    assert_eq!(run_a.waves.csv().lines().next(), Some(HEADER));
    assert_eq!(run_a.waves.time().len(), 5);
    assert_eq!(run_a.waves.time().last().copied(), Some(0.325));
    assert!(run_a.json().contains(r#""variant":"instrumented_dc""#));
    assert!(
        run_a
            .json()
            .contains(r#""Meter":{"kind":"current","from":"A","to":"B","unit":"A","value":"#)
    );
    assert!(
        !run_a
            .json()
            .split_once(r#""final_branches":"#)
            .unwrap()
            .1
            .contains(r#""Out":"#)
    );
    let a = data(&run_a, "branch", "Meter");
    assert_eq!(&a[3..6], &["A", "B", "0"]);
    assert_eq!(a[7], "0");
    near(a[6].parse().unwrap(), 2.);
    let v = data(&run_a, "sensor", "Out");
    assert_eq!(&v[3..5], &["B", "G"]);
    assert_eq!(&v[6..8], &["0", "0"]);
    near(v[5].parse().unwrap(), 8.);
    let run_b = run(&SERIES
        .replace("Meter A B", "Meter B A")
        .replace("Out B G", "Out G B"));
    near(data(&run_b, "branch", "Meter")[6].parse().unwrap(), -2.);
    near(data(&run_b, "sensor", "Out")[5].parse().unwrap(), -8.);
}

#[test]
fn existing_voltage_control_sees_only_the_solved_potentials_and_keeps_power_balance() {
    let circuit = format!(
        "{SERIES}node Dep\nvoltage-controlled-voltage Gain Dep G B G 2 1\nresistor Sink Dep G 8 ohm\n"
    );
    let r = run(&circuit);
    assert!(r.json().contains(
        r#""Gain":{"kind":"vcvs","control_from":"B","control_to":"G","gain":2,"gain_unit":"1"}"#
    ));
    near(data(&r, "branch", "Gain")[5].parse().unwrap(), 16.);
    for (i, &t) in r.waves.time().iter().enumerate() {
        near(
            r.waves.signal("P_source_delivered").unwrap().values()[i],
            56.,
        );
        near(r.waves.signal("E_resistor").unwrap().values()[i], 56. * t);
        near(r.waves.signal("E_balance").unwrap().values()[i], 0.);
    }
}

#[test]
fn sense_only_does_not_rescue_floating_nodes_and_zero_loops_fail_closed() {
    let floating = format!("{PURE_R}node U\nvoltage-sensor V U A\n");
    assert!(error(&floating).starts_with("P_FLOATING"));
    let island = format!("{PURE_R}node B\nnode C\ncurrent-sensor I B C\n");
    assert!(error(&island).starts_with("P_FLOATING"));
    let redundant = format!("{SERIES}current-sensor Twin A B\n");
    assert_eq!(
        error(&redundant),
        "P_SENSOR_RANK compatible but non-unique constraints; active branches: Drive, Meter, Twin"
    );
    let contradictory = format!("{SERIES}voltage Conflict A B 1 V\n");
    assert_eq!(
        error(&contradictory),
        "P_SENSOR_RANK inconsistent constraints; active branches: Conflict, Drive, Meter"
    );
    for (input, code) in [
        (format!("{PURE_R}voltage-sensor V A Missing\n"), "P_PORT"),
        (format!("{PURE_R}current-sensor I A A\n"), "P_PORT"),
        (format!("{SERIES}resistor Meter A G 1 ohm\n"), "P_ID"),
        (
            format!("{SERIES}capacitor C B G 1e-6 F 0 V\n"),
            "P_SENSOR_TOPOLOGY",
        ),
        (
            format!("{SERIES}switch SW A B closed\n"),
            "P_SWITCH_RANK compatible but non-unique constraints",
        ),
    ] {
        assert!(error(&input).contains(code), "{code} not found");
    }
}

#[test]
fn only_exact_sensor_statements_select_the_mode_and_combined_limits_hold() {
    assert!(error(PURE_R).starts_with("P_DYNAMIC"));
    assert_eq!(
        error(&format!("{PURE_R} # voltage-sensor Read A G\n")),
        error(PURE_R)
    );
    assert!(error(&format!("{PURE_R}voltage-sensor Read A G extra\n")).contains("P_SYNTAX"));
    assert!(error(&format!("{PURE_R}voltage-sensors Read A G\n")).contains("P_SYNTAX"));
    let mut v = PURE_R.to_string();
    for i in 0..16 {
        writeln!(v, "voltage-sensor Read{i} A G").unwrap();
    }
    assert_eq!(run(&v).waves.time(), &[0.]);
    assert!(error(&format!("{v}voltage-sensor Extra A G\n")).contains("P_LIMIT"));
    let mut nodes = PURE_R.to_string();
    for i in 1..33 {
        writeln!(nodes, "node N{i}").unwrap();
    }
    let late_probe = format!("{nodes}voltage-sensor Read A G\n");
    assert_eq!(error(&late_probe), error(&nodes));
    assert!(error(&late_probe).contains("P_LIMIT at most 32"));
    let mut devices = PURE_R.to_string();
    for i in 1..96 {
        writeln!(devices, "resistor R{i} A G 1 ohm").unwrap();
    }
    assert!(error(&format!("{devices}voltage-sensor Read A G\n")).contains("P_LIMIT at most 96"));
}
