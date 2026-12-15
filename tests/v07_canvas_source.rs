//! Read-only workbench canvas-source contract over the actual static CLI.
use ruat::{
    engineering_project::{Asset, EngineeringProject, SourceAssets},
    graph::{GRAPH_LIMIT, Graph},
    graph_document::{DOCUMENT_LIMIT, Edit, Editor, GraphDocument, NodeId, PortId, Position},
};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

const MODEL: &str = "\u{feff}# Ω 单位及中文注释。\r\nruat-graph 1\r\ntime 0.25 0.75\r\nblock src constant Ω 2\r\nblock out scope Ω\r\nwire src out\r\n";
const WORKSPACE: &str = "ruat-workspace 1\r\nvar\tx\t1\t1\t2\r\n";
const RC: &str = include_str!("../projects/rc.ruat");
const CATALOG: &str = include_str!("../data/catalog.tsv");
static SEQ: AtomicU64 = AtomicU64::new(0);

fn root() -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for _ in 0..16 {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("v07 画布正文-{}-{seq}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return dir,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{e}"),
        }
    }
    panic!("unable to allocate isolated test directory")
}

fn call(dir: &Path, action: &str, args: &[&str], payload: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(["workbench", action])
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = child.stdin.take().unwrap().write_all(payload) {
        assert_eq!(e.kind(), ErrorKind::BrokenPipe);
    }
    child.wait_with_output().unwrap()
}

fn result(p: Output, code: i32) -> String {
    let text = String::from_utf8(p.stdout).unwrap();
    assert_eq!(
        p.status.code(),
        Some(code),
        "stdout={text}\nstderr={}",
        String::from_utf8_lossy(&p.stderr)
    );
    assert!(
        p.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&p.stderr)
    );
    text
}

fn archive(source: &str, canvas: Option<&str>) -> String {
    let mut a = SourceAssets::new(source.into()).unwrap();
    a.insert(Asset::Workspace, WORKSPACE.into()).unwrap();
    if let Some(raw) = canvas {
        a.insert(Asset::Canvas, raw.into()).unwrap();
    }
    EngineeringProject::compile(a).unwrap().encode()
}

fn doc() -> GraphDocument {
    GraphDocument::import_graph(MODEL).unwrap()
}

fn moved() -> GraphDocument {
    let mut editor = Editor::new(doc());
    editor
        .apply(Edit::MoveNode {
            id: NodeId(2),
            position: Position { x: -16, y: 192 },
        })
        .unwrap();
    editor.into_document()
}

fn verify_failure(root: &Path, input: &[u8], marker: &str) {
    let s = result(call(root, "session-canvas-source", &[], input), 2);
    assert!(
        s.starts_with(r#"{"schema":1,"status":"error","message":"#),
        "{s}"
    );
    assert!(s.contains(marker), "{s}");
    assert!(!s.starts_with("ruat-canvas-source"));
}

#[test]
fn stored_mode_preserves_exact_utf8_bytes_layout_and_existing_model_contract() {
    let dir = root();
    let moved = moved();
    let mut raw = String::from("\u{feff}");
    for line in moved.encode().lines() {
        if line.starts_with("node") {
            raw.push('\u{2003}');
        }
        raw.push_str(line);
        raw.push_str("\r\n");
    }
    let project = archive(MODEL, Some(&raw));
    let original = dir.join("固定 工程.ruaw");
    fs::write(&original, &project).unwrap();
    let frozen = fs::read(&original).unwrap();
    let received = result(call(&dir, "session-canvas-source", &[], &frozen), 0);
    let exact = format!("ruat-canvas-source 1 stored\n{raw}");
    assert_eq!(received.as_bytes(), exact.as_bytes());
    let actual = GraphDocument::parse(
        received
            .strip_prefix("ruat-canvas-source 1 stored\n")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(actual, moved);
    assert_eq!(
        actual.node(NodeId(2)).unwrap().position,
        Position { x: -16, y: 192 }
    );
    assert_eq!(
        actual.connections().next().unwrap().to,
        PortId::input(NodeId(2), 0)
    );
    assert_eq!(fs::read(&original).unwrap(), frozen);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let legacy = result(call(&dir, "session-source-framed", &[], &frozen), 0);
    assert_eq!(legacy, format!("ruat-source 1\n{MODEL}"));
}

#[test]
fn absent_mode_derives_structured_initial_layout_without_writing_an_attachment() {
    let dir = root();
    let a = archive(MODEL, None);
    let s = result(call(&dir, "session-canvas-source", &[], a.as_bytes()), 0);
    let d = s.strip_prefix("ruat-canvas-source 1 derived\n").unwrap();
    assert_eq!(d, doc().encode());
    let projected = GraphDocument::parse(d).unwrap().export_graph().unwrap();
    assert_eq!(
        Graph::parse(&projected).unwrap().run().unwrap().waves.csv(),
        Graph::parse(MODEL).unwrap().run().unwrap().waves.csv()
    );
    assert_eq!(
        EngineeringProject::open(&a)
            .unwrap()
            .assets()
            .get(Asset::Canvas),
        None
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn never_substitutes_model_for_blank_unknown_invalid_or_diverging_stored_canvas() {
    let dir = root();
    let mut editor = Editor::new(doc());
    editor
        .apply(Edit::Connect {
            from: PortId::output(NodeId(1), 0),
            to: PortId::input(NodeId(2), 20),
        })
        .unwrap();
    let invalid = editor.document().encode();
    let other = GraphDocument::import_graph(&MODEL.replace("Ω 2", "Ω 3"))
        .unwrap()
        .encode();
    for (canvas, marker) in [
        ("", "invalid canvas asset byte length"),
        (
            "ruat-graph-document 1\nnext 1 1\n",
            "P_CANVAS_INVALID_GRAPH",
        ),
        ("unknown old view", "P_CANVAS_OPAQUE"),
        (&invalid, "P_CANVAS_INVALID_GRAPH"),
        (&other, "P_CANVAS_MISMATCH"),
    ] {
        // An empty asset cannot be created by the normal envelope writer;
        // manually serializing its invalid framing tests that rejection.
        if canvas.is_empty() {
            verify_failure(&dir, b"ruat-workbench 1\ncanvas 0\n\nend\n", marker);
        } else {
            verify_failure(&dir, archive(MODEL, Some(canvas)).as_bytes(), marker);
        }
    }
    // This exact v2 marker is now reserved. Construct the malformed envelope
    // beneath EngineeringProject::compile, which intentionally refuses it.
    let mut malformed_hierarchy = SourceAssets::new(MODEL.into()).unwrap();
    malformed_hierarchy
        .insert(Asset::Canvas, "ruat-graph-document 2\nnext 1 1\n".into())
        .unwrap();
    verify_failure(
        &dir,
        malformed_hierarchy.encode().as_bytes(),
        "P_CANVAS_HIERARCHY",
    );
    verify_failure(
        &dir,
        archive(MODEL, Some(&"x".repeat(DOCUMENT_LIMIT + 1))).as_bytes(),
        "D_LIMIT document too large",
    );
    let mut equation = SourceAssets::new(RC.into()).unwrap();
    equation.insert(Asset::Catalog, CATALOG.into()).unwrap();
    let equation = EngineeringProject::compile(equation).unwrap().encode();
    verify_failure(&dir, equation.as_bytes(), "P_CANVAS_MODEL");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn derivation_refuses_executable_source_that_would_overrun_normalized_graph_limit() {
    use std::fmt::Write;
    let dir = root();
    let head = "ruat-graph 1\ntime 1 2\n";
    let tail = "block out scope V\nwire c0 out\n";
    let names = (0..66)
        .map(|i| format!("block c{i} constant V 1."))
        .collect::<Vec<_>>();
    let unpadded =
        head.len() + tail.len() + names.iter().map(|prefix| prefix.len() + 1).sum::<usize>();
    let pad = GRAPH_LIMIT - unpadded;
    let mut source = head.to_owned();
    for (index, prefix) in names.iter().enumerate() {
        let digits = pad / names.len() + usize::from(index < pad % names.len());
        assert!(prefix.len() + digits <= 4096);
        writeln!(source, "{prefix}{}", "0".repeat(digits)).unwrap();
    }
    source.push_str(tail);
    assert_eq!(source.len(), GRAPH_LIMIT);
    assert!(Graph::parse(&source).is_ok());
    let draft = GraphDocument::import_graph(&source).unwrap();
    assert!(draft.encode().len() < DOCUMENT_LIMIT);
    assert!(
        draft
            .export_graph()
            .unwrap_err()
            .to_string()
            .contains("G_LIMIT graph too large")
    );
    verify_failure(
        &dir,
        archive(&source, None).as_bytes(),
        "P_CANVAS_SOURCE cannot derive an executable canvas: G_LIMIT graph too large",
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn malformed_utf8_empty_input_and_extra_cli_arguments_have_no_source_success_frame() {
    let dir = root();
    let utf8 = b"ruat-workbench 1\nview 1\n\xff\nend\n";
    verify_failure(&dir, utf8, "workbench request must be UTF-8");
    verify_failure(&dir, b"", "unsupported workbench project format");
    verify_failure(
        &dir,
        b"ruat-workbench 1\ncanvas 1048577\n",
        "invalid canvas asset byte length",
    );
    let s = result(
        call(
            &dir,
            "session-canvas-source",
            &["should-not-be-a-path"],
            archive(MODEL, None).as_bytes(),
        ),
        2,
    );
    assert!(s.contains("invalid workbench canvas command or arguments"));
    assert!(!s.starts_with("ruat-canvas-source"));
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}

#[test]
fn fourth_layer_source_round_trips_through_the_actual_worker_without_a_second_model() {
    use std::io::{BufRead, Cursor, Read};

    let dir = root();
    let moved = moved();
    let stored = format!("\u{feff}{}", moved.encode().replace('\n', "\r\n"));
    let project = archive(MODEL, Some(&stored));
    let loaded = result(
        call(&dir, "session-canvas-source", &[], project.as_bytes()),
        0,
    );
    let body = loaded
        .strip_prefix("ruat-canvas-source 1 stored\n")
        .unwrap();

    let command = format!("load\0{body}");
    let request = format!(
        "ruat-canvas/1 1 {}\n{command}ruat-canvas/1 2 4\nsave",
        command.len()
    );
    let result = result(call(&dir, "live-canvas", &[], request.as_bytes()), 0);
    let mut pipe = Cursor::new(result.into_bytes());
    for id in ["1", "2"] {
        let mut line = String::new();
        pipe.read_line(&mut line).unwrap();
        let header = line
            .strip_suffix('\n')
            .unwrap()
            .split(' ')
            .collect::<Vec<_>>();
        assert_eq!(&header[..3], &["ruat-canvas/1", id, "ok"]);
        let mut payload = vec![0; header[3].parse::<usize>().unwrap()];
        pipe.read_exact(&mut payload).unwrap();
        let text = String::from_utf8(payload).unwrap();
        if id == "1" {
            assert!(text.contains(r#""id":2,"name":"out""#));
            assert!(text.contains(r#""x":-16,"y":192"#));
            assert!(text.contains(r#""error":null"#));
        } else {
            assert_eq!(
                text,
                format!(r#"{{"text":{}}}"#, ruat::report::quote(&moved.encode()))
            );
        }
    }
    assert_eq!(pipe.position() as usize, pipe.get_ref().len());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
}
