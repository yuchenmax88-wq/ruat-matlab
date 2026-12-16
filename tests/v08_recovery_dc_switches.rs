use ruat::physics::{Physics, PhysicsRun};
use std::fmt::Write as _;

const SERIES: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node A
node B
voltage Drive S G 12 V
resistor Feed S A 3 ohm
resistor Load B G 6 ohm
";
const HEADER: &str = "time_s,P_source_delivered_W,P_resistor_W,P_balance_W,E_source_delivered_J,E_resistor_J,E_balance_J";

fn run(text: &str) -> PhysicsRun {
    Physics::parse(text).unwrap().simulate().unwrap()
}

fn error(text: &str) -> String {
    Physics::parse(text).and_then(|p| p.simulate()).unwrap_err()
}

fn near(n: f64, value: f64) {
    assert!((n - value).abs() <= 2e-12, "{n} vs {value}");
}

fn branch<'a>(p: &'a PhysicsRun, tag: &str) -> Vec<&'a str> {
    p.audit_csv()
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .find(|r| r[1] == "branch" && r[2] == tag)
        .unwrap()
}

#[test]
fn open_and_closed_share_authored_polarity_but_not_a_conductance() {
    for (from, to, sign) in [("A", "B", 1.), ("B", "A", -1.)] {
        let a = run(&format!("{SERIES}switch Cut {from} {to} open\n"));
        assert_eq!(a.waves.csv().lines().next(), Some(HEADER));
        assert!(
            a.json()
                .contains(r#""variant":"switched_dc","status":"unchecked""#)
        );
        assert!(
            a.json()
                .contains(r#""sensors":{},"switches":{"Cut":{"state":"open","#)
        );
        assert!(a.json().contains(r#""controls":{}"#));
        let open = branch(&a, "Cut");
        assert_eq!(&open[3..5], &[from, to]);
        near(open[5].parse().unwrap(), sign * 12.);
        assert_eq!(&open[6..8], &["0", "0"]);
        assert!(
            a.waves
                .signal("P_resistor")
                .unwrap()
                .values()
                .iter()
                .all(|&x| x == 0.)
        );
        assert_eq!(a.waves.time().len(), 5);
        assert_eq!(a.waves.time().last().copied(), Some(0.325));

        let b = run(&format!("{SERIES}switch Cut {from} {to} closed\n"));
        let closed = branch(&b, "Cut");
        assert_eq!(&closed[3..5], &[from, to]);
        assert_eq!(closed[5], "0");
        near(closed[6].parse().unwrap(), sign * 4. / 3.);
        assert_eq!(closed[7], "0");
        for (i, &t) in b.waves.time().iter().enumerate() {
            near(
                b.waves.signal("P_source_delivered").unwrap().values()[i],
                16.,
            );
            near(b.waves.signal("E_resistor").unwrap().values()[i], 16. * t);
            near(b.waves.signal("E_balance").unwrap().values()[i], 0.);
        }
    }
}

#[test]
fn mixed_open_does_not_conflict_with_meter_but_closed_must_fail_explicitly() {
    let half = format!("{SERIES}current-sensor Meter A B\nvoltage-sensor Read B G\n");
    let p = run(&format!("{half}switch Parallel A B open\n"));
    let open = branch(&p, "Parallel");
    assert_eq!(&open[6..8], &["0", "0"]);
    near(open[5].parse().unwrap(), 0.);
    assert!(
        p.json()
            .contains(r#""Meter":{"kind":"current","from":"A","to":"B","unit":"A","#)
    );
    assert!(
        p.json()
            .contains(r#""Read":{"kind":"voltage","from":"B","to":"G","unit":"V","#)
    );
    assert_eq!(
        error(&format!(
            "{half}switch Before B G open\nswitch Parallel A B closed\n"
        )),
        "P_SWITCH_RANK compatible but non-unique constraints; active branches: Drive, Meter, Parallel"
    );
    assert_eq!(
        error(&format!(
            "{SERIES}switch Cut A B closed\nvoltage Forced A B 1 V\n"
        )),
        "P_SWITCH_RANK inconsistent constraints; active branches: Cut, Drive, Forced"
    );
}

#[test]
fn open_never_anchors_while_a_real_closed_branch_can_fix_a_reference() {
    let input = format!("{SERIES}node Tail\n");
    let err = error(&format!("{input}switch Last Tail G open\n"));
    assert!(
        err.starts_with("P_FLOATING") && err.contains("Tail"),
        "{err}"
    );
    let p = run(&format!("{input}switch Last Tail G closed\n").replace("0.325 s", "0 s"));
    assert_eq!(p.waves.time(), &[0.]);
    assert_eq!(&branch(&p, "Last")[5..8], &["0", "0", "0"]);
    for (input, code) in [
        (format!("{SERIES}switch K A B OPEN\n"), "P_SWITCH_STATE K"),
        (
            format!("{SERIES}switch K A B open after 0.1 s\n"),
            "P_SYNTAX",
        ),
        (format!("{SERIES}switch K A A closed\n"), "P_PORT"),
        (format!("{SERIES}switch K A M closed\n"), "P_PORT"),
        (format!("{SERIES}switch Load A G open\n"), "P_ID"),
        (
            format!("{SERIES}switch K A B open\ncapacitor C B G 1e-6 F 0 V\n"),
            "P_SWITCH_TOPOLOGY C",
        ),
    ] {
        assert!(error(&input).contains(code), "expected {code}");
    }
}

#[test]
fn active_bound_counts_closed_switches_but_not_ideal_open_branches() {
    let mut input =
        String::from("ruat-physics 1\ntime 1 s 0 s\nground G\nnode S\nvoltage V S G 3 V\n");
    for i in 0..15 {
        writeln!(
            input,
            "node N{i}\nresistor R{i} N{i} G 1 ohm\nswitch S{i} S N{i} closed"
        )
        .unwrap();
    }
    let open = format!("{input}switch Extra S N0 open\n");
    assert_eq!(run(&open).waves.time(), &[0.]);
    assert!(
        error(&open.replace("Extra S N0 open", "Extra S N0 closed"))
            .contains("P_LIMIT at most 16 independent")
    );
    assert!(
        error(&format!("{open}switch OneMore S N0 open\n")).contains("P_LIMIT at most 16 switches")
    );
}
