use ruat::physics::{Physics, PhysicsRun};
use std::collections::BTreeMap;

const FORWARD: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node C
node B
node BC
node CC
voltage Base BC G 0.8 V
voltage Collector CC G 3 V
resistor RB BC B 2000 ohm
resistor RC CC C 100 ohm
bjt-npn Q C B G 1 pA 26 mV 0.99 1 0.5 1
";

fn run(s: &str) -> PhysicsRun {
    Physics::parse(s).unwrap().simulate().unwrap()
}

fn refusal(s: &str) -> String {
    Physics::parse(s).and_then(|x| x.simulate()).unwrap_err()
}

fn rows(out: &PhysicsRun) -> Vec<Vec<&str>> {
    let mut rows = out.audit_csv().lines();
    assert_eq!(
        rows.next(),
        Some("time_s,kind,label,terminal,from,to,voltage_V,current_A,power_W")
    );
    rows.map(|line| line.split(',').collect::<Vec<_>>())
        .take_while(|r| r[0] == "0")
        .collect()
}

fn measurement(out: &PhysicsRun, kind: &str, tag: &str, terminal: &str) -> [f64; 3] {
    let entries = rows(out);
    let a = entries
        .iter()
        .find(|r| r[1] == kind && r[2] == tag && r[3] == terminal)
        .unwrap();
    [a[6], a[7], a[8]].map(|s| s.parse().unwrap())
}

fn near(a: f64, b: f64, abs: f64) {
    assert!((a - b).abs() <= abs, "{a:.17e} vs {b:.17e}");
}

#[test]
fn original_three_pins_and_four_branches_form_one_grounded_dc_ledger() {
    let out = run(FORWARD);
    assert!(
        out.json()
            .contains(r#""variant":"nonlinear_bjt_npn_dc","status":"unchecked","samples":5"#)
    );
    assert!(
        out.json()
            .contains(r#""operating_region":"forward_active""#)
    );
    assert!(
        out.json()
            .contains(r#""solver":{"kind":"damped_newton_ebers_moll_npn","max_iterations":64"#)
    );
    let [vc, ic, pc] = measurement(&out, "pin", "Q", "collector");
    let [vb, ib, pb] = measurement(&out, "pin", "Q", "base");
    let [ve, ie, pe] = measurement(&out, "pin", "Q", "emitter");
    assert_eq!(ve, 0.);
    assert_eq!(pe, 0.);
    assert!(vb > 0. && vb < vc && ic > ib && ib > 0. && ie < 0.);
    let f = 1e-12 * (vb / 0.026).exp_m1();
    let r = 1e-12 * ((vb - vc) / 0.026).exp_m1();
    near(ib, (1. / 0.99 - 1.) * f + r, 2e-16);
    near(ic, f - 2. * r, 2e-16);
    near(ie, r - f / 0.99, 2e-16);
    near(ib + ic + ie, 0., 2e-16);
    assert_eq!(pc, vc * ic);
    assert_eq!(pb, vb * ib);
    let entries = rows(&out);
    assert_eq!(entries.len(), 12);
    let mut kcl = entries
        .iter()
        .filter(|r| r[1] == "node")
        .map(|r| (r[2], 0.))
        .collect::<BTreeMap<_, _>>();
    let mut heat = 0.;
    let mut supply = 0.;
    for r in entries.iter().filter(|r| r[1] != "node") {
        let i: f64 = r[7].parse().unwrap();
        *kcl.get_mut(r[4]).unwrap() += i;
        if r[1] == "branch" {
            *kcl.get_mut(r[5]).unwrap() -= i;
            match r[2] {
                "RB" => heat += 2000. * i * i,
                "RC" => heat += 100. * i * i,
                _ => supply -= r[8].parse::<f64>().unwrap(),
            }
        } else {
            assert_eq!(r[1], "pin");
            assert_eq!(r[5], "");
        }
    }
    assert_eq!(kcl.len(), 5);
    assert!(kcl.into_values().all(|i: f64| i.abs() <= 2e-14));
    let transistor = pc + pb;
    assert!(transistor > 0.);
    near(supply - heat - transistor, 0., 2e-13);
    near(
        out.waves.signal("P_bjt").unwrap().values()[0],
        transistor,
        2e-13,
    );
    near(
        out.waves.signal("E_bjt").unwrap().values()[4],
        0.325 * transistor,
        2e-13,
    );
    assert_eq!(out.waves.time().last().copied(), Some(0.325));
}

#[test]
fn raw_reverse_saturation_and_zero_boundary_are_not_switch_states() {
    let reverse = run(&FORWARD.replace("0.8 V", "-0.1 V").replace("3 V", "-1 V"));
    assert!(
        reverse
            .json()
            .contains(r#""operating_region":"reverse_active""#)
    );
    let sat = run(&FORWARD.replace("3 V", "0.05 V"));
    assert!(sat.json().contains(r#""operating_region":"saturation""#));
    let cutoff = run(&FORWARD.replace("0.8 V", "-0.15 V"));
    assert!(cutoff.json().contains(r#""operating_region":"cutoff""#));
    assert_ne!(measurement(&cutoff, "pin", "Q", "collector")[1], 0.);
    let zero = run(&FORWARD
        .replace("0.8 V", "0 V")
        .replace("3 V", "0 V")
        .replace("0.1 s 0.325 s", "1 s 0 s"));
    assert_eq!(zero.waves.time(), [0.]);
    assert!(
        zero.json()
            .contains(r#""operating_region":"junction_boundary""#)
    );
    assert!(
        zero.json()
            .contains(r#""iterations":0,"backtracks":0,"trial_evaluations":1"#)
    );
    for pin in ["collector", "base", "emitter"] {
        assert_eq!(measurement(&zero, "pin", "Q", pin), [0.; 3]);
    }
}

#[test]
fn feed_polarity_reversal_does_not_change_authored_inward_pin_signs() {
    let a = run(FORWARD);
    let b = run(&FORWARD
        .replace("voltage Base BC G 0.8 V", "voltage Base G BC -0.8 V")
        .replace("resistor RB BC B", "resistor RB B BC"));
    for pin in ["collector", "base", "emitter"] {
        assert_eq!(
            measurement(&a, "pin", "Q", pin),
            measurement(&b, "pin", "Q", pin)
        );
    }
    for tag in ["Base", "RB"] {
        let [v, i, p] = measurement(&a, "branch", tag, "");
        assert_eq!(measurement(&b, "branch", tag, ""), [-v, -i, p]);
    }
}

#[test]
fn strong_start_is_safeguarded_but_short_authored_budget_really_exhausts() {
    let stress = run(&FORWARD
        .replace("0.8 V", "5 V")
        .replace("3 V", "0.5 V")
        .replace("2000 ohm", "10000 ohm")
        .replace("100 ohm", "1 ohm")
        .replace("26 mV", "5 mV"));
    let [vb, ib, _] = measurement(&stress, "pin", "Q", "base");
    assert!(vb > 0. && vb < 0.2 && ib > 0.);
    let low = FORWARD.replace("0.8 V", "-24 V");
    assert_eq!(
        refusal(&low),
        "P_BJT_DOMAIN Q: no admissible root in the declared junction-voltage box"
    );
    let one = FORWARD.replace("0.5 1\n", "0.5 1 max-iterations 1\n");
    assert_eq!(
        refusal(&one),
        "P_BJT_CONVERGENCE Q: Newton iteration budget 1 exhausted before raw external KCL converged"
    );
}

#[test]
fn strict_typed_topology_has_no_aliases_clamps_or_mixed_modes() {
    for (doc, expected) in [
        (
            FORWARD.replace("26 mV", "26 V*s/s"),
            "line 12: P_UNIT Q: use direct A and V units and literal 1 for both alphas",
        ),
        (
            FORWARD.replace("0.5 1\n", "0.5 1 max-iterations 01\n"),
            "line 12: P_BJT_RANGE Q: max-iterations must be a canonical integer from 1 to 64",
        ),
        (
            FORWARD.replace("Q C B G", "Q C B BC"),
            "P_BJT_TOPOLOGY Q: emitter must be the declared electrical reference",
        ),
        (
            FORWARD.replace("voltage Base BC G", "voltage Base B G"),
            "P_BJT_TOPOLOGY Q: base must have its own resistive feed from a grounded voltage rail",
        ),
        (
            FORWARD.replace("resistor RC CC C", "resistor RC CC BC"),
            "P_BJT_TOPOLOGY Q: collector must have its own resistive feed from a grounded voltage rail",
        ),
        (
            FORWARD.replace("resistor RC CC C", "resistor RC BC C"),
            "P_BJT_TOPOLOGY Q: base and collector bias rails must be distinct",
        ),
        (
            format!("{FORWARD}voltage-sensor Probe C G\n"),
            "P_BJT_TOPOLOGY Probe: NPN admits only fixed resistors and independent DC voltage sources",
        ),
        (
            format!("{FORWARD}analysis dae-be\n"),
            "P_BJT_TOPOLOGY Q: NPN does not admit backward Euler",
        ),
    ] {
        assert_eq!(refusal(&doc), expected);
    }
}

#[test]
fn weak_bias_is_measured_instead_of_rounded_away() {
    let out = run(&FORWARD
        .replace("0.8 V", "1e-6 V")
        .replace("3 V", "0 V")
        .replace("2000 ohm", "100 ohm")
        .replace("26 mV", "50 mV")
        .replace("1 pA", "1e-5 A"));
    let [vc, ic, _] = measurement(&out, "pin", "Q", "collector");
    let [vb, ib, _] = measurement(&out, "pin", "Q", "base");
    assert!(vb > 0. && ic < 0. && ib > 0.);
    let f = 1e-5 * (vb / 0.05).exp_m1();
    let r = 1e-5 * ((vb - vc) / 0.05).exp_m1();
    near(ib, (1. / 0.99 - 1.) * f + r, 2e-17);
    near(ic, f - 2. * r, 2e-17);
}

#[test]
fn only_the_npn_cardinality_diagnostic_omits_its_source_line() {
    let second = "bjt-npn Q2 C B G 1 pA 26 mV 0.99 1 0.5 1";
    assert_eq!(
        refusal(&format!("{FORWARD}{second}\n")),
        "P_LIMIT at most one NPN transistor"
    );
    assert_eq!(
        refusal(&format!("{FORWARD}{second} extra\n")),
        "line 13: P_SYNTAX invalid, repeated or unsupported DC physics statement"
    );
    let two_diodes = "ruat-physics 1
time 1 s 0 s
ground G
node SUP
node N
voltage V1 SUP G 5 V
resistor R1 SUP N 1000 ohm
diode D1 N G 1e-12 A 0.026 V
diode D2 N G 1e-12 A 0.026 V
";
    assert_eq!(
        refusal(two_diodes),
        "line 9: P_LIMIT at most one Shockley diode"
    );
}
