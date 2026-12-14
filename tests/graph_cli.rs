use ruat::{Database, Unit, graph::Graph};
use std::process::Command;

#[test]
fn explicit_quantity_conversions_do_not_retag_all_reciprocal_seconds() {
    let convert = |x, a, b| {
        Unit::parse(a)
            .unwrap()
            .convert(x, Unit::parse(b).unwrap())
            .unwrap()
    };
    assert_eq!(convert(1., "Hz", "rad/s"), std::f64::consts::TAU);
    assert_eq!(convert(1., "kHz", "deg/s"), 360_000.);
    assert_eq!(convert(-360., "deg/s", "Hz"), -1.);
    assert_eq!(convert(1., "1/s", "Hz"), 1.);
    let db = "id\trevision\tvalue\tunit\treview\tsource\tconditions\nRate\t1\t2\tHz\tdemo\ta\tb\nRate\t2\t2\trad/s\tdemo\ta\tb";
    assert!(Database::parse(db).is_err());
    let bad = "ruat-graph 1\ntime 0.1 1\nblock a constant Hz 1\nblock y scope rad/s\nwire a y";
    assert!(Graph::parse(bad).unwrap_err().contains("G_TYPE"));
}

#[test]
fn cli_graph_exit_codes_and_event_report() {
    let run = |file: &str| {
        let result = Command::new(env!("CARGO_BIN_EXE_ruat"))
            .args(["graph", file])
            .output()
            .unwrap();
        (
            result.status.code(),
            String::from_utf8(result.stdout).unwrap(),
        )
    };
    let (code, text) = run("projects/minimal.graph");
    assert_eq!(code, Some(3));
    assert!(text.contains(r#""status":"unchecked""#) && text.contains(r#""value":6"#));
    let (code, text) = run("projects/reset.graph");
    assert_eq!(code, Some(3));
    assert_eq!(text.matches(r#""event":"reset""#).count(), 2);
    let (code, text) = run("projects/rc.ruat");
    assert_eq!(code, Some(2));
    assert!(text.contains("G_VERSION"));
}
