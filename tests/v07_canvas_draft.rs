//! Raw draft publication over the actual workbench CLI, without running a UI.
use ruat::graph_document::{DOCUMENT_LIMIT, Edit, Editor, GraphDocument, NodeId, PortId};
use std::{
    ffi::OsStr,
    fs,
    io::{BufRead, Cursor, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc, Barrier,
        atomic::{AtomicU64, Ordering},
    },
};

const PID: &str = include_str!("v05_session_pid.graph");
const ZERO: &str = "ruat-graph-document 1\nnext 1 1\n";
const RAW_ZERO: &str = "\u{feff}ruat-graph-document 1\r\n\u{2003}next 1 1\r\n";
static NEXT: AtomicU64 = AtomicU64::new(0);

fn scratch() -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for _ in 0..16 {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("v07 独立草稿-{}-{seq}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{e}"),
        }
    }
    panic!("could not allocate isolated directory")
}

fn start(dir: &Path, action: &str, args: &[&OsStr]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(["workbench", action])
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn send(mut child: Child, bytes: &[u8]) -> Output {
    let attempt = child.stdin.take().unwrap().write_all(bytes);
    if let Err(e) = attempt {
        assert_eq!(e.kind(), ErrorKind::BrokenPipe);
    }
    child.wait_with_output().unwrap()
}

fn save(dir: &Path, path: &Path, bytes: &[u8]) -> Output {
    send(
        start(dir, "session-canvas-draft", &[path.as_os_str()]),
        bytes,
    )
}

fn receipt(output: Output, len: usize) {
    assert_eq!(output.status.code(), Some(0), "{:?}", output);
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    let result = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        result.trim_end_matches(['\r', '\n']),
        format!(
            r#"{{"schema":1,"operation":"canvas-draft-save","status":"draft_saved","format":"ruat-graph-document 1","bytes":{len}}}"#
        ),
    );
}

fn rejected(output: Output, marker: &str) {
    assert_eq!(output.status.code(), Some(2), "{:?}", output);
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    let result = String::from_utf8(output.stdout).unwrap();
    assert!(
        result.starts_with(r#"{"schema":1,"status":"error","#)
            && result.contains(marker)
            && !result.contains("draft_saved"),
        "{result}"
    );
}

fn no_staging(dir: &Path) {
    assert!(!fs::read_dir(dir).unwrap().any(|r| {
        r.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".ruat-stage-")
    }));
}

fn reopen_in_fresh_worker(dir: &Path, path: &Path, diagnostic: &str) -> GraphDocument {
    let raw = fs::read_to_string(path).unwrap();
    let doc = GraphDocument::parse(&raw).unwrap();
    let body = format!("load\0{raw}");
    let wire = format!(
        "ruat-canvas/1 1 {}\n{body}ruat-canvas/1 2 4\nsave",
        body.len()
    );
    let reply = send(start(dir, "live-canvas", &[]), wire.as_bytes());
    assert_eq!(reply.status.code(), Some(0), "{reply:?}");
    assert!(reply.stderr.is_empty(), "{reply:?}");
    let mut pipe = Cursor::new(reply.stdout);
    for id in ["1", "2"] {
        let mut header = String::new();
        pipe.read_line(&mut header).unwrap();
        let line = header.strip_suffix('\n').unwrap();
        let tokens = line.split(' ').collect::<Vec<_>>();
        assert_eq!(&tokens[..3], &["ruat-canvas/1", id, "ok"]);
        let len = tokens[3].parse::<usize>().unwrap();
        let mut bytes = vec![0; len];
        pipe.read_exact(&mut bytes).unwrap();
        let body = String::from_utf8(bytes).unwrap();
        if id == "1" {
            assert!(body.contains(diagnostic), "{body}");
        } else {
            assert_eq!(
                body,
                format!(r#"{{"text":{}}}"#, ruat::report::quote(&doc.encode()))
            );
        }
    }
    assert_eq!(pipe.position() as usize, pipe.get_ref().len());
    doc
}

#[test]
fn empty_draft_unicode_bom_crlf_and_no_final_linefeed_survive_on_disk() {
    let dir = scratch();
    let raw = RAW_ZERO.trim_end_matches(['\r', '\n']);
    let dest = dir.join("零节点 草稿.CANVAS");
    receipt(save(&dir, &dest, raw.as_bytes()), raw.len());
    assert_eq!(fs::read(&dest).unwrap(), raw.as_bytes());
    let relocated = dir.join("跨路径 重开.canvas");
    fs::rename(&dest, &relocated).unwrap();
    let doc = reopen_in_fresh_worker(&dir, &relocated, r#""nodes":[]"#);
    assert_eq!(doc, GraphDocument::default());
    assert!(doc.compile().is_err());
    no_staging(&dir);
}

#[test]
fn missing_input_and_bad_port_twenty_can_be_saved_and_reopened_unfixed() {
    let dir = scratch();
    let mut editor = Editor::new(GraphDocument::import_graph(PID).unwrap());
    let first = editor.document().connections().next().unwrap().id;
    editor.apply(Edit::Disconnect { id: first }).unwrap();
    let missing = editor.document().clone();
    assert!(editor.undo());
    editor
        .apply(Edit::Connect {
            from: PortId::output(NodeId(4), 0),
            to: PortId::input(NodeId(2), 20),
        })
        .unwrap();
    let invalid_port = editor.into_document();
    for (path, doc, marker) in [
        ("缺失反馈.canvas", missing, "G_MISSING"),
        ("坏端口 20.canvas", invalid_port, "G_PORT"),
    ] {
        let raw = doc.encode();
        let file = dir.join(path);
        receipt(save(&dir, &file, raw.as_bytes()), raw.len());
        assert_eq!(fs::read(&file).unwrap(), raw.as_bytes());
        assert_eq!(reopen_in_fresh_worker(&dir, &file, marker), doc);
        assert!(doc.compile().unwrap_err().to_string().contains(marker));
    }
    no_staging(&dir);
}

#[test]
fn raw_byte_limit_is_enforced_without_normalizing_or_truncating() {
    let dir = scratch();
    let near = dir.join("恰好 384KiB.canvas");
    let over = dir.join("超 1 字节.canvas");
    let mut raw = RAW_ZERO.to_owned();
    raw.push_str(&"\n".repeat(DOCUMENT_LIMIT - raw.len()));
    assert_eq!(raw.len(), DOCUMENT_LIMIT);
    assert!(raw.chars().count() < DOCUMENT_LIMIT);
    receipt(save(&dir, &near, raw.as_bytes()), DOCUMENT_LIMIT);
    assert_eq!(fs::read(&near).unwrap(), raw.as_bytes());
    let saved = raw.clone();
    raw.push('\n');
    rejected(
        save(&dir, &over, raw.as_bytes()),
        "workbench request exceeds byte limit",
    );
    assert!(!over.exists());
    assert_eq!(fs::read_to_string(&near).unwrap(), saved);
    no_staging(&dir);
}

#[test]
fn wrong_extension_bad_utf8_old_graph_and_broken_structure_publish_nothing() {
    let dir = scratch();
    let dest = dir.join("不能写.canvas");
    for (payload, marker) in [
        (b"".as_slice(), "D_VERSION"),
        (b"ruat-graph-document 2\nnext 1 1\n", "D_VERSION"),
        (PID.as_bytes(), "D_VERSION"),
        (b"ruat-graph-document 1\n", "D_ID missing ID counters"),
        (
            b"ruat-graph-document 1\nnext 1 1\nnode 1 0 0 y scope V\n",
            "D_ID duplicate name or invalid stable node identity",
        ),
        (
            b"ruat-graph-document 1\nnext 1 2\nconnection 1 1 0 2 0\n",
            "D_WIRE",
        ),
        (
            b"ruat-graph-document 1\nnext 1 1\n\xff",
            "workbench request must be UTF-8",
        ),
    ] {
        rejected(save(&dir, &dest, payload), marker);
        assert!(!dest.exists());
    }
    let wrong = dir.join("别冒充工程.ruaw");
    rejected(save(&dir, &wrong, ZERO.as_bytes()), "P_CANVAS_DESTINATION");
    assert!(!wrong.exists());
    rejected(
        send(
            start(
                &dir,
                "session-canvas-draft",
                &[dest.as_os_str(), OsStr::new("--detach-reference")],
            ),
            ZERO.as_bytes(),
        ),
        "usage: workbench session-canvas-draft",
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn existing_target_is_retained_and_same_name_race_has_one_complete_winner() {
    let dir = scratch();
    let fixed = dir.join("已有 草稿.canvas");
    fs::write(&fixed, RAW_ZERO).unwrap();
    rejected(save(&dir, &fixed, ZERO.as_bytes()), "safe save refused");
    assert_eq!(fs::read(&fixed).unwrap(), RAW_ZERO.as_bytes());

    let dest = dir.join("同时另存.canvas");
    let good = GraphDocument::import_graph(PID).unwrap().encode();
    let barrier = Arc::new(Barrier::new(3));
    let start_one = |content: &str| {
        let p = start(&dir, "session-canvas-draft", &[dest.as_os_str()]);
        let gate = barrier.clone();
        let raw = content.as_bytes().to_vec();
        std::thread::spawn(move || {
            gate.wait();
            send(p, &raw)
        })
    };
    let left = start_one(RAW_ZERO);
    let right = start_one(&good);
    barrier.wait();
    let (a, b) = (left.join().unwrap(), right.join().unwrap());
    let (winner, saved, loser) = match (a.status.code(), b.status.code()) {
        (Some(0), Some(2)) => (a, RAW_ZERO, b),
        (Some(2), Some(0)) => (b, good.as_str(), a),
        got => panic!("exactly one child must publish: {got:?}"),
    };
    receipt(winner, saved.len());
    rejected(loser, "safe save refused");
    assert_eq!(fs::read(&dest).unwrap(), saved.as_bytes());
    assert_eq!(
        reopen_in_fresh_worker(&dir, &dest, r#""nodes":"#),
        GraphDocument::parse(saved).unwrap()
    );
    no_staging(&dir);
}
