use ruat::{Axis, Database, Matrix, Project, Unit, graph::Graph};
use std::{f64::consts::TAU, fs, process::Command};

const HEADER: &str = "id\trevision\tvalue\tunit\treview\tsource\tconditions\n";
// Data-only project emitted by RUAT 0.3.9 with a Celsius ambient parameter.
const OLD_PROJECT: &str = concat!(
    "ruat 2\nAmbient=Environment@1\nTauParam=Tau@1\n[database]\n",
    "id\trevision\tvalue\tunit\treview\tsource\tconditions\n",
    "Environment\t1\t20\tdegC\tdemo\ttest\troom temperature\n",
    "Tau\t1\t1\ts\tdemo\ttest\ttime constant\n",
    "[model]\nruat 1\nstep 0.1 10\nuse Tamb Ambient\nuse tau TauParam\n",
    "state T 20 degC\nrate T = (Tamb-T)/tau\ntrace T degC\n",
);

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "got {actual}, expected {expected} within {tolerance}"
    );
}

fn convert(x: f64, from: &str, to: &str) -> ruat::Result<f64> {
    Unit::parse(from)?.convert(x, Unit::parse(to)?)
}

fn cli(args: &[&str]) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(result.status.success(), "{args:?}: {stdout}");
    stdout
}

#[test]
fn equivalent_frequency_notation_and_cli() {
    for (x, from, to, expected) in [
        (1., "Hz^1", "rad/s", TAU),
        (1., "kHz", "rad/ms", TAU),
        (1., "kHz", "rad*ms^-1", TAU),
        (1., "1*Hz", "rad^1/ms^1", TAU / 1000.),
        (1., "rad/ms", "Hz", 1000. / TAU),
        (-1., "deg/ms", "Hz", -1000. / 360.),
        (1., "1/ms", "rad/s", 1000.),
    ] {
        close(convert(x, from, to).unwrap(), expected, 1e-12);
    }
    assert!(convert(1., "rad^2/s", "Hz").is_err());
    let text = cli(&["convert", "1", "Hz^1", "rad/s"]);
    let tail = text.split_once(r#""value":"#).unwrap().1;
    close(tail.split(',').next().unwrap().parse().unwrap(), TAU, 1e-12);
}

#[test]
fn legacy_revisions_and_parameter_scan_use_explicit_temperature_scales() {
    let db = format!(
        "{HEADER}Environment\t1\t20\tdegC\tdemo\ttest\tambient\n\
         Environment\t2\t293.15\tK\tdemo\ttest\tambient\n\
         Environment\t3\t68\tdegF\tdemo\ttest\tambient\n"
    );
    let db = Database::parse(&db).unwrap();
    assert!(
        db.inspect(Some("Environment@2"))
            .unwrap()
            .contains("\"unit\":\"K\"")
    );
    let project = Project::parse(OLD_PROJECT).unwrap();
    let expected = 25. - 5. * (-1_f64).exp();
    for (unit, csv) in [("K", "293.15,298.15"), ("degC", "20,25"), ("degF", "68,77")] {
        let values = Matrix::from_csv(csv).unwrap();
        let cases = project
            .grid(&[Axis {
                slot: "Ambient",
                unit,
                values: &values,
            }])
            .unwrap();
        assert_eq!(cases.len(), 2);
        close(cases[0].outputs[0].2, 20., 1e-12);
        close(cases[1].outputs[0].2, expected, 2e-6);
    }

    let path = std::env::temp_dir().join(format!("ruat-v046-unit-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let file = path.join("old.ruat");
    let csv = path.join("temps.csv");
    fs::write(&file, OLD_PROJECT).unwrap();
    fs::write(&csv, "293.15,298.15\n").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .arg("sweep")
        .arg(&file)
        .args(["Ambient", "K"])
        .arg(&csv)
        .output();
    fs::remove_file(&file).unwrap();
    fs::remove_file(&csv).unwrap();
    fs::remove_dir(&path).unwrap();
    let result = result.unwrap();
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(result.status.success(), "{text}");
    assert_eq!(text.matches(r#""value":293.15"#).count(), 1);
    assert!(text.contains(r#""value":298.15"#));
    let tail = text.rsplit_once(r#""value":"#).unwrap().1;
    close(
        tail.split('}').next().unwrap().parse().unwrap(),
        expected,
        2e-6,
    );
}

#[test]
fn legacy_compatibility_keeps_graph_and_parameter_constraints() {
    let source = "ruat-graph 1\ntime 1 0\nblock x constant rad/ms 1\nblock y scope rad/s\nwire x y";
    let run = Graph::parse(source).unwrap().run().unwrap();
    assert_eq!(run.waves.signal("y").unwrap().values(), [1000.]);
    for (from, to) in [("degC", "K"), ("Hz^1", "rad/ms"), ("1/s", "Hz^1")] {
        let graph = format!(
            "ruat-graph 1\ntime 1 0\nblock x constant {from} 1\nblock y scope {to}\nwire x y"
        );
        assert!(Graph::parse(&graph).unwrap_err().contains("G_TYPE"));
    }
    let negative_cycle = format!("{HEADER}Frequency\t1\t-2\tHz^1\tdemo\ttest\tfrequency\n");
    assert!(Database::parse(&negative_cycle).is_err());
    let negative_speed = format!("{HEADER}Speed\t1\t-2\trad/ms\tdemo\ttest\tsigned speed\n");
    assert!(Database::parse(&negative_speed).is_ok());
}
