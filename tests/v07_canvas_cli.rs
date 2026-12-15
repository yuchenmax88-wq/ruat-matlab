use ruat::{
    engineering_project::{Asset, CanvasCheck, EngineeringProject, MAX_BYTES, SourceAssets},
    graph_document::{DOCUMENT_LIMIT, Edit, Editor, GraphDocument, NodeId, PortId, Position},
};
use std::{
    ffi::OsStr,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc, Barrier,
        atomic::{AtomicU64, Ordering},
    },
};

const MODEL: &str = "\u{feff}# 原工程的 UTF-8 注释。\r\nruat-graph 1\r\ntime 0.25 0.75\r\nblock target constant V 2\r\nblock gain gain V 3\r\nblock y scope V\r\nwire target gain\r\nwire gain y\r\n";
const WORKSPACE: &str = "ruat-workspace 1\r\nvar\tx\t1\t1\t2\r\n";
const VIEW: &str = "原有视图\r\n";
const REFERENCE: &str = "time_s,y_V\n0,6\n0.25,6\n0.5,6\n0.75,6\n";
const EVIDENCE: &str = "ruat-reference 1\nsource Independent constant gain identity\nrevision fixture-v1\nconditions 2 V multiplied by 3\ntolerance y 1e-12 0\n";

static SEQ: AtomicU64 = AtomicU64::new(0);
fn scratch() -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for _ in 0..16 {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("v07 canvas 验证-{}-{seq}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{e}"),
        }
    }
    panic!("no private scratch directory");
}

fn archive(attached: Option<&str>, reference: bool) -> String {
    let mut a = SourceAssets::new(MODEL.into()).unwrap();
    a.insert(Asset::Workspace, WORKSPACE.into()).unwrap();
    a.insert(Asset::View, VIEW.into()).unwrap();
    if reference {
        a.insert(Asset::Evidence, EVIDENCE.into()).unwrap();
        a.insert(Asset::Reference, REFERENCE.into()).unwrap();
    }
    if let Some(canvas) = attached {
        a.insert(Asset::Canvas, canvas.into()).unwrap();
    }
    EngineeringProject::compile(a).unwrap().encode()
}

fn canvas() -> GraphDocument {
    GraphDocument::import_graph(MODEL).unwrap()
}

fn edit(change: Edit) -> GraphDocument {
    let mut e = Editor::new(canvas());
    e.apply(change).unwrap();
    e.into_document()
}

fn gain(value: &str) -> GraphDocument {
    edit(Edit::ConfigureNode {
        id: NodeId(2),
        unit: "V".into(),
        args: vec![value.into()],
    })
}

fn bad_port() -> GraphDocument {
    edit(Edit::Connect {
        from: PortId::output(NodeId(2), 0),
        to: PortId::input(NodeId(3), 20),
    })
}

fn frame(a: &str, canvas: &GraphDocument) -> Vec<u8> {
    format!("{}\n{a}{}", a.len(), canvas.encode()).into_bytes()
}

fn start(action: &str, args: &[&OsStr]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(["workbench", action])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn transmit(child: &mut Child, input: &[u8]) {
    let result = child.stdin.take().unwrap().write_all(input);
    if let Err(e) = result {
        assert_eq!(e.kind(), ErrorKind::BrokenPipe, "{e}");
    }
}

fn call(action: &str, args: &[&OsStr], input: &[u8]) -> Output {
    let mut child = start(action, args);
    transmit(&mut child, input);
    child.wait_with_output().unwrap()
}

fn status(out: Output, code: i32, marker: &str) -> String {
    let text = String::from_utf8(out.stdout).unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(code),
        "stdout={text}\nstderr={error}"
    );
    assert!(text.contains(marker), "missing {marker}: {text}");
    text
}

fn check(a: &str, expected: &str, code: i32) -> String {
    let text = status(
        call("session-canvas-check", &[], a.as_bytes()),
        code,
        r#""schema":1,"operation":"canvas-check""#,
    );
    assert!(
        text.contains(&format!(r#""status":"{expected}""#)),
        "{text}"
    );
    text
}

fn save(path: &Path, payload: &[u8], detach: bool) -> Output {
    let mut args = vec![path.as_os_str()];
    if detach {
        args.push(OsStr::new("--detach-reference"));
    }
    call("session-canvas-save", &args, payload)
}

fn no_temp_files(dir: &Path) {
    assert!(!fs::read_dir(dir).unwrap().any(|r| {
        r.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".ruat-stage-")
    }));
}

#[test]
fn check_distinguishes_the_five_attachment_states() {
    let current = canvas().encode();
    check(&archive(None, false), "absent", 0);
    check(&archive(Some(&current), false), "matched", 0);
    for strange in ["legacy canvas notes", "ruat-graph-document 99\nnext 1 1\n"] {
        assert!(check(&archive(Some(strange), false), "opaque", 2).contains("P_CANVAS_OPAQUE"));
    }
    assert!(
        check(
            &archive(Some(&bad_port().encode()), false),
            "invalid_graph",
            2
        )
        .contains("G_PORT")
    );
    assert!(
        check(&archive(Some(&gain("4").encode()), false), "mismatch", 2)
            .contains("P_CANVAS_MISMATCH")
    );
    status(
        call("session-canvas-check", &[], MODEL.as_bytes()),
        2,
        "unsupported workbench project format",
    );
    status(
        call("session-canvas-check", &[OsStr::new("unexpected")], &[]),
        2,
        "invalid workbench canvas command",
    );
}

#[test]
fn saved_layout_is_a_single_movable_archive_with_original_assets_and_reference() {
    let dir = scratch();
    let origin = dir.join("源 工程.ruaw");
    let dest = dir.join("画布 另存.RUAW");
    let original = archive(Some(&canvas().encode()), true);
    fs::write(&origin, &original).unwrap();
    let moved = edit(Edit::MoveNode {
        id: NodeId(2),
        position: Position { x: -16, y: 112 },
    });
    status(
        save(&dest, &frame(&original, &moved), false),
        0,
        r#""status":"saved""#,
    );
    assert_eq!(fs::read(&origin).unwrap(), original.as_bytes());
    let rel = dir.join("迁移 后");
    fs::create_dir(&rel).unwrap();
    let restored = rel.join("已搬移 工程.ruaw");
    fs::rename(&dest, &restored).unwrap();
    let stored = fs::read_to_string(&restored).unwrap();
    check(&stored, "matched", 0);
    let reopened = EngineeringProject::open(&stored).unwrap();
    for (role, raw) in [
        (Asset::Model, MODEL),
        (Asset::Workspace, WORKSPACE),
        (Asset::View, VIEW),
        (Asset::Reference, REFERENCE),
        (Asset::Evidence, EVIDENCE),
    ] {
        assert_eq!(reopened.assets().get(role), Some(raw), "{role:?}");
    }
    assert_eq!(
        GraphDocument::parse(reopened.assets().get(Asset::Canvas).unwrap()).unwrap(),
        moved
    );
    let out = status(call("run", &[restored.as_os_str()], &[]), 0, r#""value":6"#);
    assert_eq!(
        out,
        status(
            call("session-run", &[], original.as_bytes()),
            0,
            r#""value":6"#
        )
    );
    no_temp_files(&dir);
    no_temp_files(&rel);
}

#[test]
fn new_project_and_reference_detachment_have_separate_explicit_paths() {
    let dir = scratch();
    let fresh = dir.join("新 工程.ruaw");
    status(
        save(&fresh, &frame("", &gain("4")), false),
        0,
        r#""status":"saved""#,
    );
    let p = EngineeringProject::open(&fs::read_to_string(&fresh).unwrap()).unwrap();
    assert_eq!(p.canvas_check(), CanvasCheck::Matched);
    assert_eq!(p.assets().iter().count(), 2);
    assert_eq!(p.run().unwrap().waves.channels()[0].values, [8.; 4]);
    let denied = dir.join("不写.ruaw");
    status(
        save(&denied, &frame("", &gain("4")), true),
        2,
        "P_CANVAS_REFERENCE",
    );
    assert!(!denied.exists());

    let original = archive(None, true);
    let changed = frame(&original, &gain("4"));
    let new_copy = dir.join("脱离 参考.ruaw");
    status(save(&new_copy, &changed, false), 2, "P_CANVAS_REFERENCE");
    assert!(!new_copy.exists());
    status(save(&new_copy, &changed, true), 0, r#""status":"saved""#);
    let reopened = EngineeringProject::open(&fs::read_to_string(&new_copy).unwrap()).unwrap();
    assert_eq!(reopened.canvas_check(), CanvasCheck::Matched);
    assert_eq!(reopened.assets().get(Asset::Reference), None);
    assert_eq!(reopened.assets().get(Asset::Evidence), None);
    assert_eq!(reopened.assets().get(Asset::Workspace), Some(WORKSPACE));
    status(call("run", &[new_copy.as_os_str()], &[]), 3, r#""value":8"#);
    no_temp_files(&dir);
}

#[test]
fn complete_attachment_failures_do_not_replace_original_or_create_project() {
    let dir = scratch();
    let dest = dir.join("禁止.ruaw");
    let source = dir.join("旧模型.ruaw");
    for (attachment, marker) in [
        ("prior private-format canvas".to_owned(), "P_CANVAS_OPAQUE"),
        (bad_port().encode(), "P_CANVAS_INVALID_GRAPH"),
        (gain("4").encode(), "P_CANVAS_MISMATCH"),
    ] {
        let old = archive(Some(&attachment), true);
        fs::write(&source, &old).unwrap();
        let payload = frame(&old, &canvas());
        for detach in [false, true] {
            status(save(&dest, &payload, detach), 2, marker);
            assert!(!dest.exists());
            assert_eq!(fs::read_to_string(&source).unwrap(), old);
        }
        status(call("run", &[source.as_os_str()], &[]), 0, r#""value":6"#);
    }
    let legacy = call(
        "snapshot",
        &[
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("projects/rc.ruat")
                .as_os_str(),
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("data/catalog.tsv")
                .as_os_str(),
        ],
        &[],
    );
    let legacy = status(legacy, 0, "ruat-workbench 1");
    check(&legacy, "absent", 0);
    status(
        save(&dest, &frame(&legacy, &canvas()), true),
        2,
        "P_CANVAS_MODEL",
    );
    assert!(!dest.exists());
    no_temp_files(&dir);
}

#[test]
fn incomplete_new_and_existing_drafts_never_publish_a_partial_project() {
    let dir = scratch();
    let dest = dir.join("空稿.ruaw");
    let mut e = Editor::new(canvas());
    let first = e.document().connections().next().unwrap().id;
    e.apply(Edit::Disconnect { id: first }).unwrap();
    let existing = archive(None, false);
    for draft in [GraphDocument::default(), e.into_document(), bad_port()] {
        assert!(GraphDocument::parse(&draft.encode()).is_ok());
        for base in ["", &existing] {
            status(
                save(&dest, &frame(base, &draft), false),
                2,
                r#""status":"error""#,
            );
            assert!(!dest.exists());
        }
    }
    no_temp_files(&dir);
}

#[test]
fn rejects_malformed_byte_frames_wrong_extensions_and_flags_before_publication() {
    let dir = scratch();
    let dest = dir.join("无副作用.ruaw");
    let base = archive(None, false);
    let raw_draft = canvas().encode();
    let middle = base.find('原').unwrap() + 1;
    let non_utf8 = [b'0', b'\n', 0xff].to_vec();
    for (payload, mark) in [
        (non_utf8, "must be UTF-8"),
        (
            format!("{middle}\n{base}{raw_draft}").into_bytes(),
            "invalid UTF-8 byte boundary",
        ),
        (
            format!("{}\n{base}", base.len() + 10).into_bytes(),
            "truncated envelope",
        ),
        (
            format!("{}\n{raw_draft}", MAX_BYTES + 1).into_bytes(),
            "envelope exceeds byte limit",
        ),
        (
            format!("+0\n{raw_draft}").into_bytes(),
            "canonical decimal byte length",
        ),
        (
            format!("00\n{raw_draft}").into_bytes(),
            "canonical decimal byte length",
        ),
        (
            format!("0\r\n{raw_draft}").into_bytes(),
            "canonical decimal byte length",
        ),
        (b"0000000000\n".to_vec(), "canonical decimal byte length"),
        (b"0".to_vec(), "missing length"),
        (b"0\n".to_vec(), "canvas is empty"),
        (
            format!("13\nbad-envelopes{raw_draft}").into_bytes(),
            "unsupported workbench project format",
        ),
        (
            format!("0\n{raw_draft}{raw_draft}").into_bytes(),
            "D_SYNTAX",
        ),
        (
            format!("0\n{raw_draft}{}", "\n".repeat(DOCUMENT_LIMIT)).into_bytes(),
            "canvas is empty or exceeds byte limit",
        ),
    ] {
        status(save(&dest, &payload, false), 2, mark);
        assert!(!dest.exists());
    }
    let wrong = dir.join("错误扩展.canvas");
    status(
        save(&wrong, &frame("", &canvas()), false),
        2,
        "P_CANVAS_DESTINATION",
    );
    status(
        call(
            "session-canvas-save",
            &[
                dest.as_os_str(),
                OsStr::new("--detach-reference"),
                OsStr::new("--detach-reference"),
            ],
            &[],
        ),
        2,
        "usage: workbench session-canvas-save",
    );
    assert!(!wrong.exists() && !dest.exists());
    no_temp_files(&dir);
}

#[test]
fn existing_target_is_untouched_and_two_real_writers_publish_only_one_complete_copy() {
    let dir = scratch();
    let dest = dir.join("并发 目标.ruaw");
    let fixed = dir.join("已有 工程.ruaw");
    let old = archive(Some(&canvas().encode()), true);
    fs::write(&fixed, &old).unwrap();
    status(
        save(&fixed, &frame("", &gain("4")), false),
        2,
        "safe save refused",
    );
    assert_eq!(fs::read_to_string(&fixed).unwrap(), old);

    let wait = Arc::new(Barrier::new(3));
    let run = |value: &str| {
        let mut child = start("session-canvas-save", &[dest.as_os_str()]);
        let gate = wait.clone();
        let payload = frame("", &gain(value));
        std::thread::spawn(move || {
            gate.wait();
            transmit(&mut child, &payload);
            child.wait_with_output().unwrap()
        })
    };
    let left = run("4");
    let right = run("5");
    wait.wait();
    let left = left.join().unwrap();
    let right = right.join().unwrap();
    let (expected, okay, denied) = match (left.status.code(), right.status.code()) {
        (Some(0), Some(2)) => (8., left, right),
        (Some(2), Some(0)) => (10., right, left),
        other => panic!("both writers should not commit: {other:?}"),
    };
    status(okay, 0, r#""status":"saved""#);
    status(denied, 2, "safe save refused");
    let stored = fs::read_to_string(&dest).unwrap();
    let p = EngineeringProject::open(&stored).unwrap();
    assert_eq!(p.canvas_check(), CanvasCheck::Matched);
    assert_eq!(p.run().unwrap().waves.channels()[0].values, [expected; 4]);
    no_temp_files(&dir);
}

#[test]
fn standalone_canvas_export_is_not_part_of_the_native_slice() {
    let dir = scratch();
    let page = dir.join("unavailable-canvas.html");
    let module = dir.join("unused.wasm");
    let drift = archive(Some(&gain("4").encode()), false);
    check(&drift, "mismatch", 2);
    status(
        call(
            "session-canvas",
            &[module.as_os_str(), page.as_os_str()],
            drift.as_bytes(),
        ),
        2,
        "invalid workbench session command",
    );
    assert!(!page.exists());
    status(
        call("session-run", &[], drift.as_bytes()),
        3,
        r#""value":6"#,
    );
    no_temp_files(&dir);
}
