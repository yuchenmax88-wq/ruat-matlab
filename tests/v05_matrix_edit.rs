use ruat::engineering_project::{Asset, EngineeringProject, SourceAssets};
use std::{
    fs,
    io::Write,
    process::{Command, Output, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const GRAPH: &str = include_str!("../projects/minimal.graph");
const WS: &str =
    "ruat-workspace 2\nvar\tx\t1\t2\t1,-0.0\ncomplex\tZ\t2\t2\t1,2,3,4\t5,6,7,8\nhistory\tA = 99\n";

fn project(reference: bool) -> EngineeringProject {
    let mut assets = SourceAssets::new(GRAPH.into()).unwrap();
    assets.insert(Asset::Workspace, WS.into()).unwrap();
    assets
        .insert(Asset::View, "pinned operator view".into())
        .unwrap();
    if reference {
        assets
            .insert(
                Asset::Reference,
                "time_s,y_V\n0,6\n0.1,6\n0.2,6\n0.3,6\n".into(),
            )
            .unwrap();
        assets.insert(Asset::Evidence,"ruat-reference 1\nsource Ideal gain\nrevision ideal-v1\nconditions 2 V times 3\n tolerance y 1e-12 0\n".replace("\n tolerance","\ntolerance")).unwrap();
    }
    EngineeringProject::compile(assets).unwrap()
}

fn session(archive: &str, args: &[&str]) -> Output {
    let mut p = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .arg("workbench")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(archive.as_bytes())
        .unwrap();
    p.wait_with_output().unwrap()
}

#[test]
fn pure_workspace_edit_keeps_other_cells_history_and_model() {
    let p = project(false);
    let bytes = p.encode();
    let q = p.with_workspace_cell("Z", 2, 1, 7.25, Some(-1.5)).unwrap();
    let v = q.workspace().unwrap().numeric("Z").unwrap();
    assert_eq!(v.real().values(), &[1., 2., 7.25, 4.]);
    assert_eq!(v.imaginary().unwrap().values(), &[5., 6., -1.5, 8.]);
    assert_eq!(
        q.workspace().unwrap().get("x").unwrap().values()[1].to_bits(),
        (-0f64).to_bits()
    );
    assert_eq!(q.workspace().unwrap().history(), ["A = 99"]);
    assert!(q.workspace().unwrap().numeric("A").is_err());
    assert_eq!(q.source(), GRAPH);
    assert_eq!(q.assets().get(Asset::View), p.assets().get(Asset::View));
    assert_eq!(p.run().unwrap().waves.csv(), q.run().unwrap().waves.csv());
    assert_eq!(p.encode(), bytes);
}

#[test]
fn draft_preview_save_and_reopen_are_atomic_no_clobber() {
    let p = project(false);
    let bytes = p.encode();
    let staged = session(
        &bytes,
        &["session-workspace-stage", "cell x 1 2 5e-324", "show x"],
    );
    assert_eq!(staged.status.code(), Some(0));
    assert!(
        String::from_utf8(staged.stdout)
            .unwrap()
            .contains(r#""real":["1","5e-324"]"#)
    );
    let dir = std::env::temp_dir().join(format!(
        "ruat-matrix-save-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("matrix.ruaw");
    let path_text = path.to_str().unwrap();
    let save = session(
        &bytes,
        &["session-workspace-save", path_text, "cell x 1 2 5e-324"],
    );
    assert_eq!(save.status.code(), Some(0));
    let encoded = fs::read_to_string(&path).unwrap();
    let reopen = session(&encoded, &["session-workspace", "show x"]);
    assert_eq!(reopen.status.code(), Some(0));
    assert!(
        String::from_utf8(reopen.stdout)
            .unwrap()
            .contains(r#""real":["1","5e-324"]"#)
    );
    let failed = session(
        &bytes,
        &["session-workspace-save", path_text, "cell x 1 2 9"],
    );
    assert_eq!(failed.status.code(), Some(2));
    assert_eq!(fs::read_to_string(path).unwrap(), encoded);
    assert_ne!(encoded, bytes);
}

#[test]
fn invalid_and_read_only_edits_fail_explicitly() {
    let base = project(false).encode();
    for patch in [
        "cell x 1 2 NaN",
        "cell x 1 2 1e999",
        "cell x 1 2 1e-999",
        "cell x 1 2 3 4",
        "cell Z 2 1 3",
        "cell x 0 2 3",
        "cell x 9 2 3",
        "cell x 1 2 1+2",
    ] {
        let r = session(&base, &["session-workspace-stage", patch, "show x"]);
        assert_eq!(r.status.code(), Some(2), "{patch}: {:?}", r.stdout);
    }
    let p = project(true);
    assert!(
        p.with_workspace_cell("x", 1, 1, 2., None)
            .err()
            .unwrap()
            .contains("pinned reference")
    );
}
