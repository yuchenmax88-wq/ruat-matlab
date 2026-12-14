#[path = "../validation/v04.rs"]
mod suite;

use ruat::graph::Graph;

#[test]
fn seven_independent_project_references() {
    let report = suite::evaluate().unwrap();
    assert!(report.passed(), "{}", report.json());
}

#[test]
fn project_failures_are_not_accepted_as_alternate_units() {
    let rc = include_str!("../projects/rc.graph");
    for invalid in [
        rc.replace("constant mV", "constant mA"),
        rc.replace("wire current rate", "wire current rate.1"),
        rc.replace("wire current I", "wire current I\nwire current I"),
        rc.replace("wire cap drop.1", "wire drop drop.1"),
    ] {
        assert!(
            Graph::parse(&invalid).is_err(),
            "unexpected success: {invalid}"
        );
    }
}

#[test]
fn digital_feedback_is_repeatable_and_order_independent() {
    let src = include_str!("../projects/digital.graph");
    let mut reordered = "ruat-graph 1\ntime 0.012 0.012\nsolver discrete\n".to_string();
    for group in ["block ", "wire "] {
        for line in src.lines().rev().filter(|s| s.starts_with(group)) {
            reordered.push_str(line);
            reordered.push('\n');
        }
    }
    let g = Graph::parse(src).unwrap();
    let original = g.run().unwrap();
    for repeat in [
        g.run().unwrap(),
        Graph::parse(&reordered).unwrap().run().unwrap(),
    ] {
        assert_eq!(original.ticks, repeat.ticks);
        for name in ["held", "command", "output"] {
            let a = original.waves.signal(name).unwrap();
            let b = repeat.waves.signal(name).unwrap();
            assert_eq!(a.time(), b.time());
            assert_eq!(a.values(), b.values());
        }
    }
}
