use std::{fs, path::Path, process::Command};
const DB: &str = "id\trevision\tvalue\tunit\treview\tsource\tconditions\nSupply\t1\t5\tV\tdemo\tideal\tstep\nRes\t1\t1000\tohm\tpending\tbench\t25 C\nRes\t2\t2000\tohm\tdemo\tideal\t25 C\nCap\t1\t1e-6\tF\tdemo\tideal\t25 C\n";
fn cli(dir: &Path, args: &[&str], code: i32) -> String {
    let response = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let json = String::from_utf8(response.stdout).unwrap();
    assert_eq!(response.status.code(), Some(code), "{args:?} {json}");
    json
}
fn fixture(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ruat-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("db"), DB).unwrap();
    fs::write(dir.join("rc"), include_str!("../projects/rc.ruat")).unwrap();
    dir
}
const PACK: [&str; 7] = [
    "pack",
    "db",
    "rc",
    "locked",
    "R1k=Res@1",
    "C1u=Cap@1",
    "V5=Supply@1",
];
#[test]
fn snapshot_is_independent_and_auditable() {
    let dir = fixture("snapshot");
    cli(&dir, &PACK, 0);
    cli(&dir, &PACK, 2);
    fs::remove_file(dir.join("db")).unwrap();
    fs::remove_file(dir.join("rc")).unwrap();
    let output = cli(&dir, &["project", "locked", "reports"], 0);
    assert!(output.contains("Res@1") && output.contains("pending") && output.contains("bench"));
    assert_eq!(
        output.trim(),
        fs::read_to_string(dir.join("reports/result.json")).unwrap()
    );
    assert!(dir.join("reports/report.html").exists());
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn reject_invalid_revisions_and_mappings() {
    let dir = fixture("invalid");
    for (arg, why) in [
        ("R1k=Res@3", "missing"),
        ("R1k=Cap@1", "unit"),
        ("V5=Res@1", "duplicate"),
        ("unused=Res@1", "unused"),
    ] {
        let mut args = PACK;
        args[4] = arg;
        assert!(cli(&dir, &args, 2).contains(why));
    }
    for (db, why) in [
        (format!("{DB}Res\t1\t500\tohm\tdemo\tx\tx\n"), "duplicate"),
        (DB.replace("pending", "bad"), "review"),
        (DB.replace("1000", "NaN"), "finite"),
        (DB.replace("2000\tohm", "2000\tF"), "unit"),
    ] {
        fs::write(dir.join("db"), db).unwrap();
        assert!(cli(&dir, &PACK, 2).contains(why));
    }
    assert!(!dir.join("locked").exists());
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn sweep_uses_typed_vector_without_mutating_snapshot() {
    let dir = fixture("scan");
    cli(&dir, &PACK, 0);
    let scan = ["sweep", "locked", "R1k", "ohm", "values"];
    fs::write(dir.join("values"), "1000,2000").unwrap();
    let json = cli(&dir, &scan, 0);
    assert!(
        json.contains("4.96631") && json.contains("4.58957") && json.contains("unchecked"),
        "{json}"
    );
    let mut wrong = scan;
    wrong[3] = "F";
    assert!(cli(&dir, &wrong, 2).contains("unit"));
    for bad in ["-1", "1,2\n3,4", "NaN", &"1\n".repeat(65)] {
        fs::write(dir.join("values"), bad).unwrap();
        cli(&dir, &scan, 2);
    }
    cli(&dir, &["project", "locked"], 0);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn review_is_machine_readable_even_when_checks_pass() {
    let dir = fixture("review");
    cli(&dir, &PACK, 0);
    let result = cli(&dir, &["project", "locked"], 0);
    assert!(result.contains(r#""review":"pending""#));
    assert!(result.contains(r#""record":"Res@1""#));
    assert!(result.contains(r#""conditions":"25 C""#));
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn three_models_round_trip_without_waveform_drift() {
    use ruat::{Catalog, Database, Model, Project, report};
    let db = Database::parse(include_str!("../data/engineering.tsv")).unwrap();
    let legacy = Catalog::parse(include_str!("../data/catalog.tsv")).unwrap();
    for model in [
        include_str!("../projects/rc.ruat"),
        include_str!("../projects/rl.ruat"),
        include_str!("../projects/rlc.ruat"),
    ] {
        let run = Model::parse(&legacy, model).unwrap().run().unwrap();
        let slots = run
            .bindings
            .iter()
            .map(|b| format!("{}={}@1", b.id, b.id))
            .collect::<Vec<_>>();
        let packed = Project::pack(&db, model, slots.iter().map(String::as_str))
            .unwrap()
            .encode();
        let restored = Project::parse(&packed.replace('\n', "\r\n")).unwrap();
        assert_eq!(packed, restored.encode());
        let new_run = restored.run().unwrap();
        assert_eq!(new_run.status(), "pass");
        assert_eq!(report::csv(&run), report::csv(&new_run));
        assert!(Project::parse(&packed.replace("ruat 2", "ruat 9")).is_err());
        assert!(Project::parse(&packed.replace("[model]", "")).is_err());
    }
}

const BATCH: &str = "id\trevision\tvalue\tunit\treview\tsource\tconditions\nFilter\t1\tR=1000:ohm;C=1e-6:F\tdevice\tpending\tbench A\t25 C\nRef\t1\t5\tV\tpending\tbench B\troom\n";
const DECISIONS: &str = "record\tdecision\treviewer\tevidence\nFilter@1\treviewed\tReviewerA\tcalibration-123\nRef@1\trejected\tReviewerB\tmissing trace\n";
const DEVICE_PACK: [&str; 6] = [
    "pack",
    "audited",
    "model",
    "new",
    "Board=Filter@1",
    "V5=Supply@1",
];
fn devices(name: &str) -> std::path::PathBuf {
    let dir = fixture(name);
    let model = include_str!("../projects/rc.ruat")
        .replace("R1k", "Board.R")
        .replace("C1u", "Board.C");
    fs::write(dir.join("model"), model).unwrap();
    fs::write(dir.join("batch"), BATCH).unwrap();
    fs::write(dir.join("decisions"), DECISIONS).unwrap();
    dir
}

#[test]
fn device_records_move_through_review_into_one_portable_snapshot() {
    let dir = devices("device");
    let imported = cli(&dir, &["db", "import", "db", "batch", "merged"], 0);
    assert!(imported.contains(r#""changed":2"#));
    assert_eq!(fs::read_to_string(dir.join("db")).unwrap(), DB);
    let pending = cli(&dir, &["db", "inspect", "merged", "Filter@1"], 0);
    assert!(pending.contains("pending") && pending.contains("ohm") && !pending.contains("Ref@1"));
    cli(&dir, &["db", "review", "merged", "decisions", "audited"], 0);
    let info = cli(&dir, &["db", "inspect", "audited"], 0);
    assert!(info.contains("rejected") && info.contains("ReviewerB"));
    let mut rejected = DEVICE_PACK;
    rejected[5] = "V5=Ref@1";
    assert!(cli(&dir, &rejected, 2).contains("rejected"));
    cli(&dir, &DEVICE_PACK, 0);
    fs::remove_file(dir.join("audited")).unwrap();
    let result = cli(&dir, &["project", "new"], 0);
    assert_eq!(result.matches(r#""record":"Filter@1""#).count(), 2);
    assert!(result.contains("Board.R") && result.contains("Board.C"));
    assert!(result.contains(r#""reviewer":"ReviewerA""#) && result.contains("calibration-123"));
    assert!(!result.contains("Ref@1"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn batches_are_all_or_nothing_and_cannot_self_approve() {
    let dir = devices("batch");
    for bad in [
        BATCH.replace("Ref\t1", "Res\t1"),
        BATCH.replace("pending", "reviewed"),
        BATCH.replace("1e-6", "NaN"),
        BATCH.replace("C=1e-6:F", "R=1:F"),
        BATCH.replace("Ref\t1\t5\tV", "Res\t3\t5\tV"),
        BATCH.replace("Ref\t1\t5\tV", "Filter\t2\tR=1:ohm;L=2:H\tdevice"),
    ] {
        fs::write(dir.join("batch"), bad).unwrap();
        cli(&dir, &["db", "import", "db", "batch", "new"], 2);
        assert!(!dir.join("new").exists());
    }
    fs::write(dir.join("batch"), BATCH).unwrap();
    cli(&dir, &["db", "import", "db", "batch", "merged"], 0);
    cli(&dir, &["db", "import", "db", "batch", "merged"], 2);
    for bad in ["Filter@1", "Res@2", "Missing@1"] {
        fs::write(dir.join("decisions"), DECISIONS.replace("Ref@1", bad)).unwrap();
        cli(&dir, &["db", "review", "merged", "decisions", "new"], 2);
        assert!(!dir.join("new").exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn restore_and_continue_a_workspace_from_a_moved_project() {
    let dir = fixture("resume");
    fs::write(
        dir.join("start"),
        "A=[1 2;3 4]; % 结果 \\ 1\r\nb=[1;2]; x=3; v=[1000 2000];",
    )
    .unwrap();
    let original = cli(&dir, &["calc", "start", "before"], 0);
    assert!(
        original.contains(r#""kind":"matrix""#)
            && original.contains(r#""kind":"scalar""#)
            && original.contains(r#""kind":"vector""#)
    );
    let mut args = PACK.to_vec();
    args.extend(["--workspace", "before/workspace.ruws"]);
    cli(&dir, &args, 0);
    let saved = fs::read_to_string(dir.join("before/workspace.ruws")).unwrap();
    fs::remove_dir_all(dir.join("before")).unwrap();
    fs::remove_file(dir.join("start")).unwrap();
    assert_eq!(original, cli(&dir, &["resume", "locked"], 0));
    fs::write(dir.join("continue"), "y=A*b*x").unwrap();
    let result = cli(&dir, &["resume", "locked", "continue", "after"], 0);
    assert!(result.contains("[15,33]"), "{result}");
    let next = fs::read_to_string(dir.join("after/workspace.ruws")).unwrap();
    assert!(next.contains("结果") && next.contains("y=A*b*x"));
    assert!(saved.contains("结果"));
    assert_eq!(result, cli(&dir, &["resume", "after/workspace.ruws"], 0));
    cli(&dir, &["project", "locked"], 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn history_is_inert_and_variable_shapes_are_checked() {
    let dir = fixture("corrupt");
    let header = "ruat-workspace 1\nvar\tx\t1\t1\t5\n";
    fs::write(dir.join("saved"), format!("{header}history\tx=1/0\n")).unwrap();
    let res = cli(&dir, &["resume", "saved"], 0);
    assert!(res.contains("[5]"));
    for bad in [
        "var\tx\t1\t1\t6",
        "var\ty\t1\t3\t1,2",
        "var\ty\t0\t0\t",
        "var\ty\t1\t1\tNaN",
        "history\tbad\\q",
        "other",
        "var\ty\t18446744073709551615\t2\t0",
    ] {
        fs::write(dir.join("saved"), format!("{header}{bad}\n")).unwrap();
        cli(&dir, &["resume", "saved"], 2);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn grid_combines_device_fields_with_saved_vectors_in_stable_order() {
    let dir = devices("grid");
    cli(&dir, &["db", "import", "db", "batch", "audited"], 0);
    fs::write(dir.join("axes"), "r=[1000 2000];").unwrap();
    cli(&dir, &["calc", "axes", "ws"], 0);
    let mut args = DEVICE_PACK.to_vec();
    args.extend(["--workspace", "ws/workspace.ruws"]);
    cli(&dir, &args, 0);
    fs::write(dir.join("caps"), "1e-6\n2e-6").unwrap();
    let output = cli(
        &dir,
        &["grid", "new", "Board.R:ohm=@r", "Board.C:F=caps"],
        0,
    );
    assert!(output.contains(r#""status":"unchecked""#));
    assert_eq!(output.matches(r#""final":["#).count(), 4);
    let mut tail = output.as_str();
    for (r, c) in [(1000., 1e-6), (1000., 2e-6), (2000., 1e-6), (2000., 2e-6)] {
        let marker = format!(r#""inputs":[{r},{c}]"#);
        let case = tail.split_once(&marker).unwrap().1;
        tail = case
            .split_once(r#""name":"Vc","unit":"V","value":"#)
            .unwrap()
            .1;
        let vc = tail.split_once('}').unwrap().0.parse::<f64>().unwrap();
        assert!((vc - 5. * (1. - (-0.005_f64 / (r * c)).exp())).abs() < 1e-8);
    }
    cli(&dir, &["project", "new"], 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_grids_are_rejected_before_solving() {
    let dir = fixture("limits");
    cli(&dir, &PACK, 0);
    fs::write(dir.join("axis"), "1\n".repeat(64)).unwrap();
    fs::write(dir.join("small"), "1,2").unwrap();
    for (axes, msg) in [
        (vec!["R1k:F=small"], "unit"),
        (vec!["R1k:ohm=small", "R1k:ohm=small"], "duplicate"),
        (vec!["R1k:ohm=@missing"], "workspace"),
        (vec!["R1k:ohm=axis", "C1u:F=axis", "V5:V=small"], "4096"),
        (vec!["missing:V=small"], "unknown"),
    ] {
        let mut args = vec!["grid", "locked"];
        args.extend(axes);
        let err = cli(&dir, &args, 2);
        assert!(err.contains(msg), "{err}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn independent_checks_validate_only_the_selected_instance() {
    let dir = devices("checks");
    cli(&dir, &["db", "import", "db", "batch", "audited"], 0);
    let model = fs::read_to_string(dir.join("model")).unwrap();
    fs::write(dir.join("model"), model.split("check").next().unwrap()).unwrap();
    let mut args = DEVICE_PACK.to_vec();
    args.extend(["--checks", "expected"]);
    fs::write(
        dir.join("expected"),
        "check Vc 500 4.966310265004573 1e-8\n",
    )
    .unwrap();
    cli(&dir, &args, 0);
    cli(&dir, &["project", "new"], 0);
    args[3] = "invalid";
    for text in [
        "",
        "trace Vin V",
        "check I 900 0 0",
        "check I 0 0 0\nlet A = I",
    ] {
        fs::write(dir.join("expected"), text).unwrap();
        cli(&dir, &args, 2);
        assert!(!dir.join("invalid").exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn generic_device_templates_reproduce_legacy_signals_and_isolate_revisions() {
    let dir = fixture("templates");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::copy(root.join("data/engineering.tsv"), dir.join("devices")).unwrap();
    fs::copy(root.join("data/catalog.tsv"), dir.join("old")).unwrap();
    for (name, supply, device) in [
        ("rc", "V5", "Filter"),
        ("rl", "V12", "Coil"),
        ("rlc", "V5", "Resonator"),
    ] {
        fs::copy(
            root.join(format!("models/{name}.ruat")),
            dir.join("template"),
        )
        .unwrap();
        fs::copy(
            root.join(format!("validation/{name}.checks")),
            dir.join("reference"),
        )
        .unwrap();
        fs::copy(
            root.join(format!("projects/{name}.ruat")),
            dir.join("baseline"),
        )
        .unwrap();
        let output = format!("out-{name}");
        let legacy = format!("legacy-{name}");
        cli(
            &dir,
            &[
                "pack",
                "devices",
                "template",
                &format!("{name}.ruat"),
                &format!("Supply={supply}@1"),
                &format!("Stage={device}@1"),
                "--checks",
                "reference",
            ],
            0,
        );
        cli(&dir, &["project", &format!("{name}.ruat"), &output], 0);
        cli(&dir, &["run", "old", "baseline", &legacy], 0);
        assert_eq!(
            fs::read(dir.join(output).join("waveforms.csv")).unwrap(),
            fs::read(dir.join(legacy).join("waveforms.csv")).unwrap()
        );
    }
    fs::copy(root.join("models/rc.ruat"), dir.join("template")).unwrap();
    cli(
        &dir,
        &[
            "pack",
            "devices",
            "template",
            "later",
            "Stage=Filter@2",
            "Supply=V5@1",
        ],
        0,
    );
    assert!(cli(&dir, &["project", "later"], 3).contains("Filter@2"));
    assert!(cli(&dir, &["project", "rc.ruat"], 0).contains("Filter@1"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn workspace_preserves_extreme_values_history_and_orientation() {
    use ruat::{Matrix, Workspace};
    let mut ws = Workspace::default();
    ws.insert(
        "x",
        Matrix::new(
            4,
            1,
            vec![f64::MAX, -0.0, f64::MIN_POSITIVE, f64::from_bits(1)],
        )
        .unwrap(),
    )
    .unwrap();
    ws.eval("r=x'; % 中文\\路径\nA=[1,2;3,4];").unwrap();
    let restored = Workspace::parse(&ws.encode().replace('\n', "\r\n")).unwrap();
    assert_eq!(ws.history(), restored.history());
    assert_eq!(ws.variables(), restored.variables());
    assert!(restored.get("x").unwrap().values()[1].is_sign_negative());
    assert_eq!(restored.get("r").unwrap().dims(), (1, 4));
}

#[test]
fn grid_matches_full_runs_and_handles_two_uses_of_one_slot() {
    use ruat::{Axis, Matrix, Project};
    let template = include_str!("../projects/rc-locked.ruat")
        .replace("use R R1k", "use R R1k\nuse R2 R1k")
        .replace(" / R", " / R2");
    let project = Project::parse(&template).unwrap();
    let axis = Matrix::from_csv("1000,2000").unwrap();
    let cases = project
        .grid(&[Axis {
            slot: "R1k",
            unit: "ohm",
            values: &axis,
        }])
        .unwrap();
    for (i, case) in cases.iter().enumerate() {
        let text = template.replace("\t1000\t", &format!("\t{}\t", axis.values()[i]));
        let full = Project::parse(&text).unwrap().run().unwrap();
        for (trace, (_, _, value)) in full.traces.iter().zip(&case.outputs) {
            assert_eq!(trace.values.last(), Some(value));
        }
    }
    assert_eq!(project.run().unwrap().status(), "pass");
}
