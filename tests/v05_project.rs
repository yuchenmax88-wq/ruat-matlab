use ruat::{
    Catalog, Model, Project, Workspace,
    engineering_project::{Asset, EngineeringProject, ReferenceStatus, SourceAssets},
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

const MINIMAL: &str = include_str!("../projects/minimal.graph");
const FILTER: &str = include_str!("../projects/filter.ruat");
const LEGACY: &str = include_str!("../projects/rc.ruat");
const CATALOG: &str = include_str!("../data/catalog.tsv");

fn compile(model: &str) -> EngineeringProject {
    EngineeringProject::compile(SourceAssets::new(model.to_owned()).unwrap()).unwrap()
}

#[test]
fn round_trip_preserves_exact_utf8_model_workspace_and_opaque_assets() {
    let model = format!("\u{feff}# 中英注释\n{}\n# end\n", MINIMAL).replace("\n", "\r\n");
    let ws = "ruat-workspace 1\r\nvar\tx\t1\t1\t2\r\nhistory\tx=99\r\n";
    let mut a = SourceAssets::new(model.clone()).unwrap();
    for (role, text) in [
        (Asset::Workspace, ws),
        (Asset::View, "{\"note\":\"raw view\"}\n"),
        (Asset::Canvas, " draft with own format\r\n"),
    ] {
        a.insert(role, text.to_owned()).unwrap()
    }
    let p = EngineeringProject::compile(a).unwrap();
    let encoded = p.encode();
    let restored = EngineeringProject::open(&encoded).unwrap();
    assert_eq!(restored.source().as_bytes(), model.as_bytes());
    assert_eq!(restored.assets().get(Asset::Workspace), Some(ws));
    assert_eq!(
        restored.assets().get(Asset::Canvas),
        Some(" draft with own format\r\n")
    );
    assert_eq!(restored.encode(), encoded);
    assert_eq!(
        restored
            .workspace()
            .unwrap()
            .get("x")
            .unwrap()
            .scalar()
            .unwrap(),
        2.
    );
    assert_eq!(restored.run().unwrap().exit(), 3);
    assert!(restored.with_source(MINIMAL.to_owned(), false).is_err());
}

#[test]
fn malformed_unknown_ambiguous_and_trailing_envelopes_are_rejected() {
    let bad = [
        "ruat-workbench 1\nmodel 11\nabc\nend\n",
        "ruat-workbench 2\nend\n",
        "ruat-workbench 1\nviewer 1\nx\nend\n",
        "ruat-workbench 1\nmodel 1\n中\nend\n",
        "ruat-workbench 1\nmodel 1\na\nmodel 1\nb\nend\n",
        "ruat-workbench 1\nmodel 2\nx\0\nend\n",
        "ruat-workbench 1\nmodel 00\n\nend\n",
        "ruat-workbench 1\nend\nmore\n",
        "ruat-workbench 1\nend\n",
    ];
    for input in bad {
        assert!(EngineeringProject::open(input).is_err(), "{input:?}")
    }
    let mut a = SourceAssets::new(FILTER.into()).unwrap();
    a.insert(Asset::Workspace, "ruat-workspace 1\n".into())
        .unwrap();
    assert!(EngineeringProject::compile(a).is_err());
    let mut a = SourceAssets::new(MINIMAL.into()).unwrap();
    a.insert(Asset::Evidence, "ruat-reference 1\n".into())
        .unwrap();
    assert!(EngineeringProject::compile(a).is_err());
    let mut a = SourceAssets::new(MINIMAL.into()).unwrap();
    a.insert(Asset::Catalog, CATALOG.to_owned()).unwrap();
    assert!(EngineeringProject::compile(a).is_err());
}

#[test]
fn native_legacy_equations_and_engine_outputs_are_unchanged() {
    let mut p = SourceAssets::new(LEGACY.to_owned()).unwrap();
    p.insert(Asset::Catalog, CATALOG.to_owned()).unwrap();
    let p = EngineeringProject::compile(p).unwrap();
    let legacy = Model::parse(&Catalog::parse(CATALOG).unwrap(), LEGACY)
        .unwrap()
        .run()
        .unwrap();
    let r = p.run().unwrap();
    assert_eq!(r.waves.csv(), ruat::report::csv(&legacy));
    assert_eq!(r.engine_result, ruat::report::json(&legacy));
    assert_eq!(r.point_checks, "pass");
    assert_eq!(r.independent.status, ReferenceStatus::Unchecked);
    let p = EngineeringProject::open(&compile(FILTER).encode()).unwrap();
    let direct = Project::parse(FILTER).unwrap().run().unwrap();
    let r = p.run().unwrap();
    assert_eq!(r.waves.csv(), ruat::report::csv(&direct));
    assert_eq!(r.engine_result, ruat::report::json(&direct));
    assert_eq!(p.workspace().unwrap().history().len(), 1);
    let voltage = r.waves.signal("Vc").unwrap();
    for (&t, &value) in voltage.time().iter().zip(voltage.values()) {
        assert!((value + 5. * (-1000. * t).exp_m1()).abs() <= 1e-8);
    }
    assert!(p.inspection().contains(r#""reference":null"#));
}

fn reference(scale: f64, unit: &str, axis: &str, meta: &str) -> Result<EngineeringProject, String> {
    let mut a = SourceAssets::new(MINIMAL.into())?;
    a.insert(
        Asset::Reference,
        format!("time_s,y_{unit}\n0,6\n0.1,6\n0.2,{scale}\n{axis},6\n"),
    )?;
    a.insert(Asset::Evidence,format!("ruat-reference 1\nsource Constant gain identity\nrevision ideal-v1\nconditions 2 V times 3 for t in [0,.3]\n{meta}\n"))?;
    EngineeringProject::compile(a)
}

#[test]
fn authoritative_computation_and_pinned_comparison_are_separate() {
    let meta = "tolerance y 1e-12 0";
    let pass = reference(6., "V", ".3", meta).unwrap();
    assert!(
        pass.with_source(MINIMAL.replace("gain V 3", "gain V 4"), false)
            .is_err()
    );
    let changed = pass
        .with_source(MINIMAL.replace("gain V 3", "gain V 4"), true)
        .unwrap();
    assert_eq!(changed.run().unwrap().exit(), 3);
    assert!(!changed.inspection().contains("ideal-v1"));
    let r = pass.run().unwrap();
    assert_eq!(r.point_checks, "unchecked");
    assert_eq!(r.independent.status, ReferenceStatus::Pass);
    assert_eq!(r.independent.rows[0].samples, 4);
    assert_eq!(r.exit(), 0);
    assert!(r.json().contains("declared_by_author") && r.json().contains("not_verified"));
    let fail = reference(7., "V", ".3", meta).unwrap().run().unwrap();
    assert_eq!(fail.independent.status, ReferenceStatus::Fail);
    assert_eq!(fail.independent.rows[0].metrics.first_failure, Some(2));
    assert_eq!(fail.exit(), 1);
    for p in [
        reference(6., "mV", ".3", meta),
        reference(6., "V", ".299", meta),
    ] {
        let r = p.unwrap().run().unwrap();
        assert_eq!(r.exit(), 2);
        assert_eq!(r.waves.channels()[0].values, [6.; 4]);
        assert_eq!(r.independent.status, ReferenceStatus::Error);
    }
    assert!(reference(6., "V", ".3", "tolerance other 0 0").is_err());
    assert!(reference(6., "V", ".3", "tolerance y NaN 0").is_err());
}

static SEQ: AtomicU64 = AtomicU64::new(0);
fn isolated() -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for _ in 0..10 {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = base.join(format!("v05 QA-{}-{n}", std::process::id()));
        match fs::create_dir(&p) {
            Ok(()) => return p,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{e}"),
        }
    }
    panic!("isolated test directory already used")
}
fn cli(args: &[&str], data: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ruat"));
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if data.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().unwrap();
    if let Some(data) = data {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(data.as_bytes())
            .unwrap();
    }
    child.wait_with_output().unwrap()
}
fn status(r: Output, code: i32) -> String {
    let text = String::from_utf8(r.stdout).unwrap();
    assert_eq!(r.status.code(), Some(code), "{text}");
    text
}

#[test]
fn science_cli_scope_preserves_workbench_without_exposing_later_features() {
    let help = status(cli(&["--help"], None), 0);
    let workbench_help = status(cli(&["workbench", "help"], None), 0);
    assert!(help.contains("ruat workbench help"));
    assert!(workbench_help.contains("ruat workbench inspect"));
    // Packing opaque attachments still does not interpret their payload.
    assert!(workbench_help.contains("[--canvas PATH]"));
    let archive = compile(MINIMAL).encode();
    for command in [
        "data",
        "data-mapped",
        "scatter",
        "histogram",
        "categories",
        "fiber",
        "legacy-fiber",
    ] {
        assert!(
            help.lines()
                .any(|line| line.starts_with(&format!("ruat {command} "))
                    || line.starts_with(&format!("ruat {command}|")))
        );
        let body = status(cli(&[command], None), 2);
        assert!(body.contains(r#""status":"error""#), "{command}: {body}");
    }
    let script = status(cli(&["workbench", "session-script-run"], Some("A=2;")), 0);
    assert!(script.contains(r#""status":"computed""#));
    assert!(script.contains(r#""data":[2]"#));
    assert!(!help.lines().any(|line| line.starts_with("ruat canvas ")));
    let body = status(cli(&["canvas"], None), 2);
    assert!(body.contains(r#""status":"error""#), "canvas: {body}");
    let mat4_help = help
        .lines()
        .filter(|line| line.starts_with("ruat mat4 "))
        .collect::<Vec<_>>();
    assert_eq!(
        mat4_help,
        [
            "ruat mat4 inspect FILE.mat",
            "ruat mat4 import FILE.mat NEW.ruws [NAME ...]",
            "ruat mat4 export FILE.ruws NEW.mat [NAME ...]",
        ]
    );
    let body = status(cli(&["mat4"], None), 2);
    assert!(body.contains(r#""status":"error""#), "mat4: {body}");
    assert!(body.contains("P_MAT4_USAGE"), "mat4: {body}");
    for command in [
        "session-canvas-check",
        "session-canvas-source",
        "session-canvas-save",
        "session-canvas-draft",
        "live-canvas",
    ] {
        assert!(workbench_help.contains(&format!("ruat workbench {command} ")));
    }
    let canvas = status(
        cli(&["workbench", "session-canvas-check"], Some(&archive)),
        0,
    );
    assert!(canvas.contains(r#""status":"absent""#), "{canvas}");
    for command in [
        "session-canvas",
        "session-canvas-html",
        "session-canvas-subsystem",
        "session-science-project-open",
    ] {
        assert!(!workbench_help.contains(&format!("ruat workbench {command} ")));
        let body = status(cli(&["workbench", command], Some(&archive)), 2);
        assert!(body.contains(r#""status":"error""#), "{command}: {body}");
    }
}

#[test]
fn cli_save_as_is_exact_and_refuses_collision_or_invalid_source() {
    let dir = isolated();
    let original = dir.join("原始模型 graph");
    let path = dir.join("带空格的副本.ruaw");
    let model = format!("# 保留 CRLF\\n{MINIMAL}")
        .replace("\\n", "\r\n")
        .replace("\r\r\n", "\r\n");
    fs::write(&original, &model).unwrap();
    let f = original.to_str().unwrap();
    let p = path.to_str().unwrap();
    status(cli(&["workbench", "pack", f, p], None), 0);
    assert_eq!(status(cli(&["workbench", "source", p], None), 0), model);
    let original_pack = fs::read(&path).unwrap();
    status(cli(&["workbench", "save-as", p, p], None), 2);
    assert_eq!(fs::read(&path).unwrap(), original_pack);
    let bad = dir.join("bad.ruaw");
    status(
        cli(
            &["workbench", "save-edit", p, bad.to_str().unwrap()],
            Some("bad"),
        ),
        2,
    );
    assert!(!bad.exists());
    let edited = dir.join("edited.ruaw");
    let new = edited.to_str().unwrap();
    status(
        cli(
            &["workbench", "save-edit", p, new],
            Some(&model.replace("gain V 3", "gain V 4")),
        ),
        0,
    );
    let exp = dir.join("calculated");
    let json = status(
        cli(&["workbench", "run", new, exp.to_str().unwrap()], None),
        3,
    );
    assert!(json.contains(r#""value":8"#) && json.contains(r#""point_checks":"unchecked""#));
    let wave = fs::read_to_string(exp.join("waveforms.csv")).unwrap();
    assert_eq!(
        ruat::Waveforms::parse_csv(&wave)
            .unwrap()
            .signal("y")
            .unwrap()
            .values(),
        [8.; 4]
    );
    assert_eq!(fs::read_to_string(&original).unwrap(), model);
    assert_eq!(fs::read(&path).unwrap(), original_pack);
    assert!(!dir.read_dir().unwrap().any(|d| {
        d.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".ruat-stage-")
    }));
}

#[test]
fn frozen_session_is_not_changed_by_a_file_on_disk() {
    let dir = isolated();
    let input = dir.join("current.graph");
    fs::write(&input, MINIMAL).unwrap();
    let archive = status(
        cli(&["workbench", "snapshot", input.to_str().unwrap()], None),
        0,
    );
    fs::write(&input, MINIMAL.replace("gain V 3", "gain V 5")).unwrap();
    let r = status(cli(&["workbench", "session-run"], Some(&archive)), 3);
    assert!(r.contains(r#""value":6"#));
    let copy = dir.join("session copy.ruaw");
    let edited = MINIMAL.replace("gain V 3", "gain V 4");
    let body = format!("{}\n{archive}{edited}", archive.len());
    status(
        cli(
            &["workbench", "session-edit", copy.to_str().unwrap()],
            Some(&body),
        ),
        0,
    );
    assert!(
        status(cli(&["workbench", "run", copy.to_str().unwrap()], None), 3)
            .contains(r#""value":8"#)
    );
    let workspace = Workspace::parse("ruat-workspace 1\nvar\tx\t1\t1\t1\n").unwrap();
    assert_eq!(workspace.history().len(), 0);
}

#[test]
fn concurrent_writers_publish_only_one_complete_project() {
    let dir = isolated();
    let left = dir.join("left.graph");
    let right = dir.join("right.graph");
    fs::write(&left, MINIMAL).unwrap();
    fs::write(&right, MINIMAL.replace("gain V 3", "gain V 4")).unwrap();
    let dest = dir.join("same.ruaw");
    let p = dest.to_str().unwrap();
    let spawn = |src: &Path| {
        Command::new(env!("CARGO_BIN_EXE_ruat"))
            .args(["workbench", "pack", src.to_str().unwrap(), p])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let a = spawn(&left);
    let b = spawn(&right);
    let a = a.wait_with_output().unwrap();
    let b = b.wait_with_output().unwrap();
    assert!(matches!(
        (a.status.code(), b.status.code()),
        (Some(0), Some(2)) | (Some(2), Some(0))
    ));
    let project = EngineeringProject::open(&fs::read_to_string(dest).unwrap()).unwrap();
    let expected = if a.status.success() { 6. } else { 8. };
    assert_eq!(
        project.run().unwrap().waves.signal("y").unwrap().values(),
        [expected; 4]
    );
}
