//! Real redirected-pipe contract tests (no GUI and no shell subprocess).
#[path = "../src/graph_edit/session.rs"]
mod shared;

use ruat::{graph_document::DOCUMENT_LIMIT, report::quote};
use shared::{Session, evaluate};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

const PID: &str = include_str!("v05_session_pid.graph");
const MIXED: &str = include_str!("v05_session_multirate.graph");
const REQUEST_MAX: usize = DOCUMENT_LIMIT + 16 * 1024;
const REPLY_MAX: usize = 8 * 1024 * 1024;

fn process(extra: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(["workbench", "live-canvas"])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

struct Worker {
    child: Child,
    out: BufReader<ChildStdout>,
    last: u64,
    reference: Session,
}

impl Worker {
    fn new() -> Self {
        let mut child = process(&[]);
        let out = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            out,
            last: 0,
            reference: Session::default(),
        }
    }

    fn raw(&mut self, bytes: &[u8]) {
        let input = self.child.stdin.as_mut().unwrap();
        input.write_all(bytes).unwrap();
        input.flush().unwrap();
    }

    fn reply(&mut self) -> (String, String) {
        let mut header = Vec::new();
        let read = (&mut self.out)
            .take(65)
            .read_until(b'\n', &mut header)
            .unwrap();
        assert!((1..=64).contains(&read), "header size {read}");
        assert_eq!(header.pop(), Some(b'\n'));
        let header = String::from_utf8(header).unwrap();
        let fields = header.split(' ').collect::<Vec<_>>();
        assert_eq!(fields.len(), 4);
        assert_eq!(fields[0], "ruat-canvas/1");
        assert_eq!(fields[1], self.last.to_string());
        assert!(matches!(fields[2], "ok" | "error"));
        let len: usize = fields[3].parse().unwrap();
        assert_eq!(fields[3], len.to_string());
        assert!((1..=REPLY_MAX).contains(&len));
        let mut bytes = vec![0; len];
        self.out.read_exact(&mut bytes).unwrap();
        (fields[2].to_owned(), String::from_utf8(bytes).unwrap())
    }

    fn cmd(&mut self, fields: &[&str]) -> String {
        let text = fields.join("\0");
        self.last += 1;
        let header = format!("ruat-canvas/1 {} {}\n", self.last, text.len());
        // Separate writes prove the receiver is not treating transport chunks
        // as complete messages. Plain UTF-8 payload can contain NUL and LF.
        self.raw(header.as_bytes());
        self.raw(text.as_bytes());
        let (status, actual) = self.reply();
        let (expected_status, expected) = match evaluate(&mut self.reference, &text) {
            Ok(result) => ("ok", result),
            Err(e) => ("error", format!(r#"{{"requestError":{}}}"#, quote(&e))),
        };
        assert_eq!(
            status, expected_status,
            "request {} {}",
            self.last, fields[0]
        );
        assert!(
            actual.as_bytes() == expected.as_bytes(),
            "response bytes differ for request {} {}",
            self.last,
            fields[0]
        );
        actual
    }

    fn finish(mut self, expected_exit: i32) -> String {
        drop(self.child.stdin.take());
        let mut remainder = Vec::new();
        self.out.read_to_end(&mut remainder).unwrap();
        assert!(
            remainder.is_empty(),
            "unexpected trailing stdout {remainder:?}"
        );
        let code = self.child.wait().unwrap().code();
        let mut errors = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut errors)
            .unwrap();
        assert_eq!(code, Some(expected_exit), "{errors}");
        if expected_exit == 0 {
            assert!(errors.is_empty(), "{errors}");
        }
        errors
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn has(text: &str, marker: &str) {
    assert!(
        text.contains(marker),
        "missing {marker}: {}",
        &text[..text.floor_char_boundary(text.len().min(512))]
    );
}

#[test]
fn one_real_child_builds_pid_steps_pauses_and_hands_off_the_same_waveform() {
    let mut worker = Worker::new();
    has(&worker.cmd(&["new"]), r#""nodes":[]"#);
    worker.cmd(&["time", "0.0025", "1.5"]);
    worker.cmd(&["solver", "rk4"]);
    for fields in [
        ["add", "target", "step", "V", "0.2 0 1", "0", "96"],
        ["add", "error", "sum", "V", "+-", "192", "96"],
        [
            "add",
            "controller",
            "pid",
            "V",
            "V 4.625 4.5 0.09375 0.25 -100 100",
            "384",
            "96",
        ],
        ["add", "plant", "transfer", "V", "V 1 1,1", "576", "96"],
        ["add", "output", "scope", "V", "", "768", "96"],
    ] {
        worker.cmd(&fields);
    }
    for (from, to) in [("1", "2"), ("2", "3"), ("3", "4"), ("4", "5")] {
        worker.cmd(&["wire", from, "0", to, "0"]);
    }
    let missing = worker.cmd(&["snapshot"]);
    has(&missing, "G_MISSING");
    has(&missing, r#""port":{"node":2,"side":"input","index":1}"#);
    has(&worker.cmd(&["export"]), "G_MISSING");
    has(
        &worker.cmd(&["wire", "4", "0", "2", "1"]),
        r#""error":null"#,
    );

    let bad = worker.cmd(&["wire", "4", "0", "2", "20"]);
    has(&bad, "G_PORT");
    has(&bad, r#""target":{"kind":"wire","id":6}"#);
    has(&worker.cmd(&["undo"]), r#""redo":true"#);
    has(&worker.cmd(&["redo"]), r#""target":{"kind":"wire","id":6}"#);
    has(&worker.cmd(&["undo"]), r#""error":null"#);
    let confirmed = worker.cmd(&["save"]);
    has(&confirmed, "ruat-graph-document 1");
    has(&confirmed, "connection 5 4 0 2 1");

    let expected = worker.cmd(&["run"]);
    has(&expected, r#""samples":601"#);
    let csv = worker.cmd(&["csv"]);
    let fresh = worker.cmd(&["live-new"]);
    has(&fresh, r#""status":"paused""#);
    has(&fresh, r#""boundary":null"#);
    has(&worker.cmd(&["live-result"]), "not completed");
    let first = worker.cmd(&["live-step"]);
    has(&first, r#""index":0,"time":0"#);
    assert_eq!(worker.cmd(&["live-advance"]), first);
    has(&worker.cmd(&["live-resume"]), r#""status":"running""#);
    has(&worker.cmd(&["live-advance"]), r#""index":1"#);
    let frozen = worker.cmd(&["live-pause"]);
    assert_eq!(worker.cmd(&["live-advance"]), frozen);
    request_error(
        &worker.cmd(&["load", "ruat-graph 1\nblock x 无效💡 V 3\ntime 0.1 1\n"]),
        "无效💡",
    );
    assert_eq!(worker.cmd(&["live-status"]), frozen);
    has(&worker.cmd(&["live-step"]), r#""index":2"#);
    worker.cmd(&["live-resume"]);
    for i in 3..=600 {
        has(&worker.cmd(&["live-advance"]), &format!(r#""index":{i},"#));
    }
    has(&worker.cmd(&["live-status"]), r#""status":"finished""#);
    assert!(worker.cmd(&["live-result"]) == expected);
    assert!(worker.cmd(&["csv"]) == csv);
    has(&worker.cmd(&["sample", "0", "600"]), r#""timeText":"1.5""#);
    request_error(&worker.cmd(&["live-result"]), "no current simulation");
    worker.finish(0);
}

fn request_error(reply: &str, text: &str) {
    has(reply, r#"{"requestError":"#);
    has(reply, text);
}

#[test]
fn independent_children_and_source_revisions_never_share_history_or_results() {
    let (mut a, mut b) = (Worker::new(), Worker::new());
    a.cmd(&["load", PID]);
    b.cmd(&["load", MIXED]);
    let a_before = a.cmd(&["save"]);
    let b_before = b.cmd(&["save"]);
    assert_ne!(a_before, b_before);
    a.cmd(&["run"]);
    b.cmd(&["live-new"]);
    let b0 = b.cmd(&["live-step"]);
    a.cmd(&["move", "3", "385", "143", "16"]);
    request_error(&a.cmd(&["csv"]), "no current computed result");
    has(&a.cmd(&["undo"]), r#""redo":true"#);
    assert_eq!(a.cmd(&["save"]), a_before);
    assert_eq!(b.cmd(&["save"]), b_before);
    assert_eq!(b.cmd(&["live-status"]), b0);
    a.cmd(&["live-new"]);
    a.cmd(&["live-step"]);
    a.cmd(&["new"]);
    request_error(&a.cmd(&["live-status"]), "no current simulation");
    request_error(&a.cmd(&["sample", "0", "0"]), "no current computed result");
    has(&a.cmd(&["snapshot"]), r#""undo":false,"redo":false"#);
    a.finish(0);
    b.cmd(&["live-resume"]);
    for i in 1..=30 {
        has(&b.cmd(&["live-advance"]), &format!(r#""index":{i},"#));
    }
    has(&b.cmd(&["live-status"]), r#""eventCount":8"#);
    assert_eq!(b.cmd(&["save"]), b_before);
    b.finish(0);
}

#[test]
fn utf8_caps_and_recoverable_errors_preserve_the_latest_confirmed_document() {
    let mut worker = Worker::new();
    let text = format!("\u{feff}# 测试 💡\r\n{PID}");
    has(&worker.cmd(&["load", &text]), r#""error":null"#);
    let saved = worker.cmd(&["save"]);
    request_error(&worker.cmd(&[""]), "unknown canvas command");
    request_error(&worker.cmd(&["未知 💡"]), "unknown canvas command");
    request_error(
        &worker.cmd(&["move", "9", "nan", "0", "16"]),
        "expected integer",
    );
    // Include a valid draft rather than misclassifying an oversized command.
    let doc = ruat::graph_document::GraphDocument::import_graph(PID)
        .unwrap()
        .encode();
    let at_cap = format!("{doc}{}", "\n".repeat(DOCUMENT_LIMIT - doc.len()));
    has(&worker.cmd(&["load", &at_cap]), r#""error":null"#);
    request_error(
        &worker.cmd(&["load", &(at_cap + "\n")]),
        "D_LIMIT document too large",
    );
    request_error(
        &worker.cmd(&[&"x".repeat(REQUEST_MAX)]),
        "unknown canvas command",
    );
    assert_eq!(worker.cmd(&["save"]), saved);
    worker.finish(0);
}

#[test]
fn large_csv_uses_the_bounded_framed_reply_and_keeps_precise_values() {
    let mut worker = Worker::new();
    let graph =
        "ruat-graph 1\ntime 0.00005 1\nblock src constant V 7\nblock out scope V\nwire src out\n";
    worker.cmd(&["load", graph]);
    has(&worker.cmd(&["run"]), r#""samples":20001"#);
    let full = worker.cmd(&["csv"]);
    assert!(full.len() > REQUEST_MAX);
    has(&full, "time_s,out_V");
    has(
        &worker.cmd(&["sample", "0", "20000"]),
        r#""timeText":"1","value":7,"valueText":"7""#,
    );
    worker.finish(0);
}

fn failure(bytes: &[u8], message: &str) {
    let mut child = process(&[]);
    let send = child.stdin.take().unwrap().write_all(bytes);
    if let Err(e) = send {
        assert_eq!(e.kind(), ErrorKind::BrokenPipe);
    }
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty(), "unexpected stdout for {bytes:?}");
    has(&String::from_utf8(result.stderr).unwrap(), message);
}

#[test]
fn malformed_wire_frames_fail_closed_without_unframed_stdout() {
    for (input, error) in [
        ("ruat-canvas/2 1 3\nnew", "expected ruat-canvas/1"),
        ("ruat-canvas/1 2 3\nnew", "start at 1"),
        ("ruat-canvas/1 0 3\nnew", "start at 1"),
        ("ruat-canvas/1 01 3\nnew", "invalid request ID"),
        ("ruat-canvas/1 +1 3\nnew", "invalid request ID"),
        (
            "ruat-canvas/1 18446744073709551616 3\nnew",
            "invalid request ID",
        ),
        ("ruat-canvas/1 1 03\nnew", "invalid request byte length"),
        ("ruat-canvas/1 1 +3\nnew", "invalid request byte length"),
        ("ruat-canvas/1 1 3\r\nnew", "invalid request byte length"),
        ("ruat-canvas/1 1 409601\n", "request exceeds byte limit"),
        (
            "ruat-canvas/1 1 18446744073709551616\n",
            "invalid request byte length",
        ),
        ("ruat-canvas/1 1 4\nnew", "could not read complete request"),
        ("ruat-canvas/1 1 3 extra\nnew", "expected ruat-canvas/1"),
        ("ruat-canvas/1 1  3\nnew", "expected ruat-canvas/1"),
        ("ruat-canvas/1\t1 3\nnew", "expected ruat-canvas/1"),
        ("ruat-canvas/1 1 3", "oversized or truncated header"),
    ] {
        failure(input.as_bytes(), error);
    }
    failure(b"ruat-canvas/1 1 1\n\xff", "request must be UTF-8");
    failure(b"ruat-canva\xffs/1 1 3\nnew", "header is not ASCII");
    failure(&[b'x'; 65], "oversized or truncated header");
    let invalid = process(&["unexpected"]).wait_with_output().unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
    has(
        &String::from_utf8(invalid.stderr).unwrap(),
        "takes no arguments",
    );
    Worker::new().finish(0);
}

#[test]
fn repeated_or_skipped_id_and_trailing_garbage_terminate_after_last_acknowledgement() {
    for bad in [
        b"ruat-canvas/1 2 3\nnew".as_slice(),
        b"ruat-canvas/1 4 3\nnew",
        b"\n",
    ] {
        let mut worker = Worker::new();
        worker.cmd(&["load", PID]);
        has(&worker.cmd(&["save"]), "ruat-graph-document 1");
        worker.raw(bad);
        has(&worker.finish(2), "P_LIVE_CANVAS_FRAME");
    }
}

#[test]
fn largest_structural_draft_still_gets_snapshot_and_save_replies() {
    use std::fmt::Write;

    let mut nodes = (1..=512)
        .map(|id| format!("node {id} -16 32 n{id} constant V "))
        .collect::<Vec<_>>();
    let mut rest = String::new();
    for id in 1..=4096 {
        writeln!(rest, "connection {id} 1 0 2 20").unwrap();
    }

    const HEAD: &str = "ruat-graph-document 1\nnext 513 4097\ntime 0.01 1\n";
    let bytes = HEAD.len() + rest.len() + nodes.iter().map(|s| s.len() + 2).sum::<usize>();
    // GraphDocument reserves 20 decimal digits for both next-ID counters.
    let bound = DOCUMENT_LIMIT - (20 - "513".len() - "4097".len());
    let mut remaining = bound - bytes;
    for row in &mut nodes {
        let pad = remaining.min(4095);
        // A structurally valid token that expands when JSON is escaped.
        row.push_str(&"\"".repeat(pad));
        row.push_str("1\n");
        remaining -= pad;
    }
    assert_eq!(remaining, 0);
    let draft = format!("{HEAD}{}{rest}", nodes.concat());
    assert_eq!(draft.len(), bound);
    assert!(ruat::graph_document::GraphDocument::parse(&draft).is_ok());
    let mut worker = Worker::new();
    let snapshot = worker.cmd(&["load", &draft]);
    has(&snapshot, r#""id":512,"name":"n512""#);
    assert!(snapshot.contains(r#""id":4096,"from":1"#));
    assert!(snapshot.len() > REQUEST_MAX);
    let saved = worker.cmd(&["save"]);
    assert_eq!(saved, format!(r#"{{"text":{}}}"#, quote(&draft)));
    assert!(saved.len() > REQUEST_MAX);
    worker.finish(0);
}

#[test]
fn oversized_solver_reply_is_fatal_before_any_success_frame_and_cache_can_reopen() {
    use std::fmt::Write;

    // Long fixed decimal renderings plus 12 channels can exceed 8 MiB
    // without coming close to the sample count or CPU work limit.
    let mut strict = String::from(
        "ruat-graph 1\ntime 1e300 1.19e303\nsolver discrete\nblock src constant V 5e-324\n",
    );
    for index in 0..12 {
        writeln!(strict, "block y{index} scope V\nwire src y{index}").unwrap();
    }
    let mut worker = Worker::new();
    has(&worker.cmd(&["load", &strict]), r#""error":null"#);
    let cached = worker.cmd(&["save"]);
    let oversized = evaluate(&mut worker.reference, "run").unwrap();
    assert!(
        oversized.len() > REPLY_MAX,
        "reply size {}",
        oversized.len()
    );
    println!(
        "bounded worker refused an otherwise valid {}-byte reply",
        oversized.len()
    );
    let next = worker.last + 1;
    worker.raw(format!("ruat-canvas/1 {next} 3\nrun").as_bytes());
    has(&worker.finish(2), "reply exceeds byte limit");
    let doc = ruat::graph_document::GraphDocument::import_graph(&strict)
        .unwrap()
        .encode();
    let mut replacement = Worker::new();
    has(&replacement.cmd(&["load", &doc]), r#""error":null"#);
    assert_eq!(replacement.cmd(&["save"]), cached);
    request_error(
        &replacement.cmd(&["sample", "0", "0"]),
        "no current computed result",
    );
    replacement.finish(0);
}

fn native_port_shapes(worker: &mut Worker) -> String {
    const COMMAND: &str = "native-port-shapes";
    worker.last += 1;
    worker.raw(format!("ruat-canvas/1 {} {}\n{COMMAND}", worker.last, COMMAND.len()).as_bytes());
    let (status, text) = worker.reply();
    assert_eq!(status, "ok");
    let expected = worker
        .reference
        .document()
        .declared_port_counts()
        .map(|(id, counts)| {
            let (inputs, outputs) = counts.map_or((-1, -1), |(i, o)| (i as i32, o as i32));
            format!(r#"{{"id":{},"inputs":{inputs},"outputs":{outputs}}}"#, id.0)
        })
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(text, format!(r#"{{"schema":1,"nodes":[{expected}]}}"#));
    text
}

#[test]
fn declared_port_shapes_are_local_when_the_document_does_not_compile() {
    let mut worker = Worker::new();
    worker.cmd(&["new"]);
    assert_eq!(
        native_port_shapes(&mut worker),
        r#"{"schema":1,"nodes":[]}"#
    );
    worker.cmd(&["time", "0.01", "1"]);
    worker.cmd(&["add", "src", "constant", "V", "2", "0", "96"]);
    worker.cmd(&["add", "sum", "sum", "V", "+-", "192", "96"]);
    worker.cmd(&["add", "out", "scope", "V", "", "384", "96"]);
    let incomplete = worker.cmd(&["snapshot"]);
    has(&incomplete, "G_MISSING");
    has(&incomplete, r#""inputs":-1,"outputs":-1"#);
    let known = native_port_shapes(&mut worker);
    assert_eq!(
        known,
        r#"{"schema":1,"nodes":[{"id":1,"inputs":0,"outputs":1},{"id":2,"inputs":2,"outputs":1},{"id":3,"inputs":1,"outputs":0}]}"#
    );
    assert_eq!(worker.cmd(&["snapshot"]), incomplete);

    worker.cmd(&["wire", "1", "0", "2", "20"]);
    let bad_wire = worker.cmd(&["snapshot"]);
    has(&bad_wire, "G_PORT");
    has(&bad_wire, r#""port":{"node":2,"side":"input","index":20}"#);
    assert_eq!(native_port_shapes(&mut worker), known);
    assert_eq!(worker.cmd(&["snapshot"]), bad_wire);
    worker.cmd(&["undo"]);
    assert_eq!(native_port_shapes(&mut worker), known);
    has(&worker.cmd(&["redo"]), "G_PORT");
    worker.cmd(&["undo"]);

    worker.cmd(&["add", "bad_kind", "unrecognized", "V", "", "576", "96"]);
    worker.cmd(&["add", "bad_arity", "mux", "V", "17", "768", "96"]);
    worker.cmd(&["add", "bad_unit", "abs", "no_such_unit", "", "960", "96"]);
    let invalid = native_port_shapes(&mut worker);
    assert_eq!(
        invalid,
        r#"{"schema":1,"nodes":[{"id":1,"inputs":0,"outputs":1},{"id":2,"inputs":2,"outputs":1},{"id":3,"inputs":1,"outputs":0},{"id":4,"inputs":-1,"outputs":-1},{"id":5,"inputs":-1,"outputs":-1},{"id":6,"inputs":-1,"outputs":-1}]}"#
    );
    let corrected = worker.cmd(&["configure", "5", "V", "7"]);
    has(&corrected, "G_BLOCK bad_kind");
    has(
        &native_port_shapes(&mut worker),
        r#"{"id":5,"inputs":7,"outputs":1}"#,
    );
    worker.cmd(&["undo"]);
    assert_eq!(native_port_shapes(&mut worker), invalid);
    worker.cmd(&["redo"]);
    let current = native_port_shapes(&mut worker);
    worker.cmd(&["move", "3", "385", "143", "16"]);
    let drafted = worker.cmd(&["save"]);
    assert_eq!(native_port_shapes(&mut worker), current);
    request_error(
        &worker.cmd(&["native-port-shapes", "unexpected-field"]),
        "unknown canvas command",
    );
    assert_eq!(worker.cmd(&["save"]), drafted);
    assert_eq!(native_port_shapes(&mut worker), current);
    worker.finish(0);
}

#[test]
fn declaration_matches_compiled_mux_demux_counts_but_not_vector_widths() {
    use std::fmt::Write;

    let mut text = String::from(
        "ruat-graph 1\ntime 0.25 0.5\nblock src constant V 2\nblock pack mux V 16\nblock split demux V 16\nblock out scope V\n",
    );
    for index in 0..16 {
        writeln!(text, "wire src pack.{index}").unwrap();
    }
    text.push_str("wire pack split\nwire split.15 out\n");
    let doc = ruat::graph_document::GraphDocument::import_graph(&text).unwrap();
    let compiled = doc.compile().unwrap();
    for (id, actual) in doc.declared_port_counts() {
        let name = &doc.node(id).unwrap().name;
        let from_graph = compiled.blocks().find(|b| &b.id == name).unwrap();
        assert_eq!(
            actual,
            Some((from_graph.inputs.len(), from_graph.outputs.len()))
        );
    }
    let mux = compiled.blocks().find(|b| b.id == "pack").unwrap();
    let demux = compiled.blocks().find(|b| b.id == "split").unwrap();
    assert_eq!(
        (mux.inputs.len(), mux.outputs.len(), mux.outputs[0].width),
        (16, 1, 16)
    );
    assert_eq!(
        (
            demux.inputs.len(),
            demux.outputs.len(),
            demux.inputs[0].width
        ),
        (1, 16, 16)
    );

    let mut worker = Worker::new();
    let ready = worker.cmd(&["load", &text]);
    has(&ready, r#""error":null"#);
    let shapes = native_port_shapes(&mut worker);
    assert_eq!(
        shapes,
        r#"{"schema":1,"nodes":[{"id":1,"inputs":0,"outputs":1},{"id":2,"inputs":16,"outputs":1},{"id":3,"inputs":1,"outputs":16},{"id":4,"inputs":1,"outputs":0}]}"#
    );
    let initial = worker.cmd(&["save"]);
    worker.cmd(&["run"]);
    let csv = worker.cmd(&["csv"]);
    assert_eq!(native_port_shapes(&mut worker), shapes);
    assert_eq!(worker.cmd(&["csv"]), csv);
    worker.cmd(&["live-new"]);
    let step = worker.cmd(&["live-step"]);
    assert_eq!(native_port_shapes(&mut worker), shapes);
    assert_eq!(worker.cmd(&["live-status"]), step);

    let mismatch = worker.cmd(&["configure", "2", "V", "4"]);
    has(&mismatch, "G_PORT");
    let reduced = native_port_shapes(&mut worker);
    has(&reduced, r#"{"id":2,"inputs":4,"outputs":1}"#);
    has(&reduced, r#"{"id":3,"inputs":1,"outputs":16}"#);
    worker.cmd(&["undo"]);
    assert_eq!(native_port_shapes(&mut worker), shapes);
    worker.cmd(&["load", &doc.encode()]);
    assert_eq!(native_port_shapes(&mut worker), shapes);
    assert_eq!(worker.cmd(&["save"]), initial);
    worker.finish(0);
}

fn wave_command(worker: &mut Worker, fields: &[&str], ok: bool) -> String {
    let text = fields.join("\0");
    worker.last += 1;
    worker.raw(format!("ruat-canvas/1 {} {}\n", worker.last, text.len()).as_bytes());
    worker.raw(text.as_bytes());
    let (status, reply) = worker.reply();
    assert_eq!(
        &status,
        if ok { "ok" } else { "error" },
        "{}",
        &reply[..reply.floor_char_boundary(reply.len().min(160))]
    );
    reply
}

// For the fixed schema of these responses only: all cells are restricted
// ASCII numbers. Check the whole numeric matrix, not just a few checkpoints.
fn wave_matrix(text: &str) -> Vec<Vec<&str>> {
    if text.is_empty() {
        return Vec::new();
    }
    text.strip_prefix("[\"")
        .unwrap()
        .strip_suffix("\"]")
        .unwrap()
        .split("\"],[\"")
        .map(|row| row.split("\",\"").collect())
        .collect()
}

fn check_wave_page(
    reply: &str,
    phase: &str,
    status: &str,
    committed: usize,
    range: std::ops::Range<usize>,
    expected: &ruat::graph::GraphRun,
    exported: &mut String,
) {
    assert!(reply.len() < 384 * 1024);
    let headers = expected
        .waves
        .channels()
        .iter()
        .map(|trace| {
            format!(
                r#"{{"name":{},"unit":{}}}"#,
                quote(&trace.name),
                quote(&trace.unit)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let prefix = format!(
        r#"{{"schema":1,"phase":"{phase}","status":"{status}","committed":{committed},"start":{},"next":{},"channels":[{headers}],"rows":["#,
        range.start, range.end
    );
    let (rows, bits) = reply
        .strip_prefix(&prefix)
        .unwrap()
        .strip_suffix("]}")
        .unwrap()
        .split_once(r#"],"bits":["#)
        .unwrap();
    let (rows, bits) = (wave_matrix(rows), wave_matrix(bits));
    assert_eq!(rows.len(), range.len());
    assert_eq!(bits.len(), range.len());
    for (index, (row, codes)) in range.zip(rows.into_iter().zip(bits)) {
        let channels = expected.waves.channels();
        assert_eq!(row.len(), channels.len() + 1);
        assert_eq!(row.len(), codes.len());
        let values = std::iter::once(expected.waves.time()[index])
            .chain(channels.iter().map(|trace| trace.values[index]));
        for ((&cell, code), value) in row.iter().zip(codes).zip(values) {
            assert_eq!(cell, format!("{value:.17e}"));
            assert_eq!(code, format!("{:016x}", value.to_bits()));
            assert_eq!(cell.parse::<f64>().unwrap().to_bits(), value.to_bits());
            assert_eq!(u64::from_str_radix(code, 16).unwrap(), value.to_bits());
        }
        use std::fmt::Write;
        writeln!(exported, "{}", row.join(",")).unwrap();
    }
}

fn page(worker: &mut Worker, start: usize, limit: usize) -> String {
    wave_command(
        worker,
        &["native-wave-page", &start.to_string(), &limit.to_string()],
        true,
    )
}

fn projected_live_finish(worker: &mut Worker, total: usize, already: usize) {
    wave_command(worker, &["live-resume"], true);
    for index in already..total {
        let reply = wave_command(worker, &["live-advance"], true);
        has(&reply, &format!(r#""index":{index},"#));
        if index + 1 == total {
            has(&reply, r#""status":"finished""#);
        }
    }
}

fn compare_sealed_pages(
    worker: &mut Worker,
    expected: &ruat::graph::GraphRun,
    mut exported: String,
) -> String {
    let total = expected.waves.time().len();
    let seal = wave_command(worker, &["native-live-seal"], true);
    let channels = expected
        .waves
        .channels()
        .iter()
        .map(|trace| {
            format!(
                r#"{{"name":{},"unit":{}}}"#,
                quote(&trace.name),
                quote(&trace.unit)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        seal,
        format!(
            r#"{{"schema":1,"status":"finished","committed":{total},"solver":{},"accepted":{},"rejected":{},"eventCount":{},"channels":[{channels}]}}"#,
            quote(expected.solver.name()),
            expected.accepted,
            expected.rejected,
            expected.events.len(),
        )
    );
    request_error(
        &wave_command(worker, &["native-live-seal"], false),
        "D_LIVE",
    );
    request_error(
        &wave_command(worker, &["live-status"], false),
        "no current simulation",
    );
    let mut max_bytes = 0;
    for start in (0..total).step_by(512) {
        let reply = page(worker, start, 512);
        max_bytes = max_bytes.max(reply.len());
        check_wave_page(
            &reply,
            "result",
            "finished",
            total,
            start..total.min(start + 512),
            expected,
            &mut exported,
        );
    }
    check_wave_page(
        &page(worker, total, 512),
        "result",
        "finished",
        total,
        total..total,
        expected,
        &mut exported,
    );
    request_error(
        &wave_command(
            worker,
            &["native-wave-page", &(total + 1).to_string(), "1"],
            false,
        ),
        "committed rows",
    );
    // One same run, every cell, and bounded response independent of run length.
    println!(
        "native waveform {total} rows × {} columns, largest reply {max_bytes} bytes",
        expected.waves.channels().len() + 1,
    );
    exported
}

fn wave_csv_header(run: &ruat::graph::GraphRun) -> String {
    use std::fmt::Write;
    let mut header = String::from("time_s");
    for trace in run.waves.channels() {
        write!(header, ",{}_{}", trace.name, trace.unit).unwrap();
    }
    header.push('\n');
    header
}

#[test]
fn native_pages_pid_and_off_grid_bdf2_and_preserve_raw_csv_and_fences() {
    let mut pid = Worker::new();
    let mut mixed = Worker::new();
    let pid_run = ruat::graph::Graph::parse(PID).unwrap().run().unwrap();
    let mixed_run = ruat::graph::Graph::parse(MIXED).unwrap().run().unwrap();
    assert_eq!(pid_run.waves.time().len(), 15_001);
    assert_eq!(mixed_run.waves.time().len(), 31);
    assert_eq!(mixed_run.events.len(), 8);
    for (worker, graph) in [(&mut pid, PID), (&mut mixed, MIXED)] {
        worker.cmd(&["load", graph]);
        request_error(
            &wave_command(worker, &["native-wave-page", "0", "1"], false),
            "D_RESULT",
        );
        worker.cmd(&["live-new"]);
    }
    check_wave_page(
        &page(&mut pid, 0, 512),
        "live",
        "paused",
        0,
        0..0,
        &pid_run,
        &mut String::new(),
    );
    request_error(
        &wave_command(&mut pid, &["native-live-seal"], false),
        "D_LIVE",
    );
    for (start, limit) in [
        ("00", "1"),
        ("+0", "1"),
        ("−0", "1"),
        ("18446744073709551616", "1"),
        ("0", "00"),
        ("0", "513"),
        ("0", ""),
        ("0", "0"),
        ("1", "1"),
    ] {
        request_error(
            &wave_command(&mut pid, &["native-wave-page", start, limit], false),
            "D_PAGE",
        );
    }
    request_error(
        &wave_command(&mut pid, &["native-wave-page", "0", "2", ""], false),
        "D_PAGE",
    );
    request_error(
        &wave_command(&mut pid, &["native-live-stop", ""], false),
        "D_LIVE",
    );
    assert_eq!(pid.cmd(&["live-status"]), pid.cmd(&["live-advance"]));
    let first = pid.cmd(&["live-step"]);
    let single = page(&mut pid, 0, 1);
    assert_eq!(pid.cmd(&["live-status"]), first);
    assert_eq!(page(&mut pid, 0, 512), single);
    check_wave_page(
        &single,
        "live",
        "paused",
        1,
        0..1,
        &pid_run,
        &mut String::new(),
    );
    pid.cmd(&["live-resume"]);
    check_wave_page(
        &page(&mut pid, 0, 1),
        "live",
        "running",
        1,
        0..1,
        &pid_run,
        &mut String::new(),
    );
    pid.cmd(&["live-advance"]);
    pid.cmd(&["live-pause"]);
    let before = page(&mut pid, 0, 1);
    let later = page(&mut pid, 1, 1);
    assert_eq!(page(&mut pid, 0, 1), before); // backwards reads do not move a server cursor
    check_wave_page(
        &later,
        "live",
        "paused",
        2,
        1..2,
        &pid_run,
        &mut String::new(),
    );

    // Separate live instance remains untouched while PID advances/pauses.
    check_wave_page(
        &page(&mut mixed, 0, 1),
        "live",
        "paused",
        0,
        0..0,
        &mixed_run,
        &mut String::new(),
    );
    let pid_draft = pid.cmd(&["save"]);
    projected_live_finish(&mut pid, 15_001, 2);
    projected_live_finish(&mut mixed, 31, 0);
    check_wave_page(
        &page(&mut pid, 15_000, 512),
        "live",
        "finished",
        15_001,
        15_000..15_001,
        &pid_run,
        &mut String::new(),
    );
    let pid_export = compare_sealed_pages(&mut pid, &pid_run, wave_csv_header(&pid_run));
    let mixed_export = compare_sealed_pages(&mut mixed, &mixed_run, wave_csv_header(&mixed_run));
    for (worker, raw) in [(&mut pid, &pid_export), (&mut mixed, &mixed_export)] {
        assert_eq!(
            wave_command(worker, &["csv"], true),
            format!(r#"{{"text":{}}}"#, quote(raw))
        );
    }
    assert_eq!(pid.cmd(&["save"]), pid_draft);
    pid.cmd(&["move", "3", "547", "192", "16"]);
    request_error(
        &wave_command(&mut pid, &["native-wave-page", "0", "1"], false),
        "D_RESULT",
    );
    pid.cmd(&["undo"]);
    assert_eq!(pid.cmd(&["save"]), pid_draft);
    request_error(
        &wave_command(&mut pid, &["native-wave-page", "0", "1"], false),
        "D_RESULT",
    );
    pid.cmd(&["new"]);
    request_error(
        &wave_command(&mut pid, &["native-wave-page", "0", "1"], false),
        "D_RESULT",
    );
    let tail = page(&mut mixed, 30, 1);
    check_wave_page(
        &tail,
        "result",
        "finished",
        31,
        30..31,
        &mixed_run,
        &mut String::new(),
    );
    pid.finish(0);
    mixed.finish(0);
}

#[test]
fn native_pages_seal_traces_too_large_for_legacy_preview() {
    use std::fmt::Write;
    let mut strict = String::from(
        "ruat-graph 1\ntime 1e300 1.19e303\nsolver discrete\nblock src constant V 5e-324\n",
    );
    for index in 0..12 {
        writeln!(strict, "block y{index} scope V\nwire src y{index}").unwrap();
    }
    let expected = ruat::graph::Graph::parse(&strict).unwrap().run().unwrap();
    let total = expected.waves.time().len();
    assert!(total > 1024);
    assert_eq!(expected.waves.channels().len(), 12);
    // Existing test also proves that the same legacy preview on the
    // real process exceeds 8 MiB and terminates the old request path.
    let mut worker = Worker::new();
    worker.cmd(&["load", &strict]);
    worker.cmd(&["live-new"]);
    projected_live_finish(&mut worker, total, 0);
    let csv = compare_sealed_pages(&mut worker, &expected, wave_csv_header(&expected));
    has(&csv, "4.94065645841246544e-324");
    assert_eq!(
        wave_command(&mut worker, &["csv"], true),
        format!(r#"{{"text":{}}}"#, quote(&csv))
    );
    worker.finish(0);
}

#[test]
fn native_pages_keep_signed_zero_utf8_and_stop_without_losing_draft_or_undo() {
    let strict = "ruat-graph 1\ntime 0.5 1\nsolver discrete\
\nblock z constant V 0\nblock negative gain V -1\nblock probe scope µV\
\nwire z negative\nwire negative probe\n";
    let expected = ruat::graph::Graph::parse(strict).unwrap().run().unwrap();
    assert_eq!(
        expected.waves.channels()[0].values[0].to_bits(),
        (-0.0f64).to_bits()
    );
    let mut worker = Worker::new();
    worker.cmd(&["load", strict]);
    let original = worker.cmd(&["save"]);
    worker.cmd(&["move", "3", "777", "222", "16"]);
    let moved = worker.cmd(&["save"]);
    assert_ne!(moved, original);
    worker.cmd(&["live-new"]);
    worker.cmd(&["live-step"]);
    let front = page(&mut worker, 0, 1);
    has(&front, "\"-0.00000000000000000e0\"");
    has(&front, "\"8000000000000000\"");
    has(&front, "µV");
    check_wave_page(
        &front,
        "live",
        "paused",
        1,
        0..1,
        &expected,
        &mut String::new(),
    );
    for _ in 0..2 {
        assert_eq!(
            wave_command(&mut worker, &["native-live-stop"], true),
            r#"{"schema":1,"status":"stopped"}"#
        );
    }
    request_error(
        &wave_command(&mut worker, &["native-wave-page", "0", "1"], false),
        "D_RESULT",
    );
    request_error(
        &wave_command(&mut worker, &["live-advance"], false),
        "D_LIVE",
    );
    assert_eq!(worker.cmd(&["save"]), moved);
    worker.cmd(&["undo"]);
    assert_eq!(worker.cmd(&["save"]), original);
    worker.cmd(&["redo"]);
    assert_eq!(worker.cmd(&["save"]), moved);
    worker.finish(0);
}

#[test]
fn native_page_does_not_leak_a_partially_recorded_failed_boundary() {
    let prefix = "ruat-graph 1\ntime 1 2\nsolver discrete\
\nblock src step V 1 2 1e308\nblock a_ok scope V\nblock z_overflow scope mV\
\nwire src a_ok\nwire src z_overflow\n";
    let reference = prefix.replace("1e308", "2");
    let expected = ruat::graph::Graph::parse(&reference)
        .unwrap()
        .run()
        .unwrap();
    let mut worker = Worker::new();
    worker.cmd(&["load", prefix]);
    worker.cmd(&["live-new"]);
    has(&worker.cmd(&["live-step"]), r#""index":0"#);
    let failed = worker.cmd(&["live-step"]);
    has(&failed, r#""status":"failed""#);
    has(&failed, "z_overflow");
    has(&failed, "unit conversion out of range");
    check_wave_page(
        &page(&mut worker, 0, 512),
        "live",
        "failed",
        1,
        0..1,
        &expected,
        &mut String::new(),
    );
    check_wave_page(
        &page(&mut worker, 1, 512),
        "live",
        "failed",
        1,
        1..1,
        &expected,
        &mut String::new(),
    );
    request_error(
        &wave_command(&mut worker, &["native-wave-page", "2", "1"], false),
        "D_PAGE",
    );
    request_error(
        &wave_command(&mut worker, &["native-live-seal"], false),
        "D_LIVE",
    );
    request_error(&wave_command(&mut worker, &["csv"], false), "D_RESULT");
    wave_command(&mut worker, &["native-live-stop"], true);
    request_error(
        &wave_command(&mut worker, &["native-wave-page", "0", "1"], false),
        "D_RESULT",
    );
    worker.finish(0);
}

#[test]
fn terminal_handoff_keeps_recording_buffers_and_leaves_editor_intact() {
    use ruat::graph::SessionStatus;
    let mut session = Session::default();
    evaluate(&mut session, &format!("load\0{MIXED}")).unwrap();
    let original = evaluate(&mut session, "save").unwrap();
    evaluate(&mut session, "live-new").unwrap();
    assert!(session.native_seal().is_err());
    for _ in 0..31 {
        evaluate(&mut session, "live-step").unwrap();
    }
    let live = session.native_wave().unwrap();
    assert_eq!(
        (live.phase, live.status, live.times.len()),
        ("live", SessionStatus::Finished, 31)
    );
    let time_ptr = live.times.as_ptr();
    let scope_ptr = live.channels[0].values.as_ptr();
    let run = session.native_seal().unwrap();
    assert_eq!(run.waves.time().as_ptr(), time_ptr);
    assert_eq!(run.waves.channels()[0].values.as_ptr(), scope_ptr);
    let finished = session.native_wave().unwrap();
    assert_eq!(
        (finished.phase, finished.status),
        ("result", SessionStatus::Finished)
    );
    assert_eq!(finished.times.as_ptr(), time_ptr);
    assert_eq!(finished.channels[0].values.as_ptr(), scope_ptr);
    session.native_stop();
    assert!(session.native_wave().is_err());
    assert_eq!(evaluate(&mut session, "save").unwrap(), original);
}

#[test]
fn native_pages_bound_max_headers_and_can_export_more_than_legacy_csv_cell_cap() {
    use std::fmt::Write;
    let mut strict =
        String::from("ruat-graph 1\ntime 0.00005 1\nsolver discrete\nblock src constant V 7\n");
    let unit = format!("mV{}", "*1".repeat(47));
    assert_eq!(unit.len(), 96);
    for index in 0..12 {
        let name = format!("out{}{index:02}", "x".repeat(43));
        assert_eq!(name.len(), 48);
        writeln!(strict, "block {name} scope {unit}\nwire src {name}").unwrap();
    }
    let expected = ruat::graph::Graph::parse(&strict).unwrap().run().unwrap();
    let total = expected.waves.time().len();
    assert_eq!(total, 20_001);
    assert_eq!(expected.waves.channels().len(), 12);
    let mut worker = Worker::new();
    worker.cmd(&["load", &strict]);
    worker.cmd(&["run"]);
    request_error(&worker.cmd(&["csv"]), "D_LIMIT");
    let mut exported = wave_csv_header(&expected);
    for start in (0..total).step_by(512) {
        check_wave_page(
            &page(&mut worker, start, 512),
            "result",
            "finished",
            total,
            start..total.min(start + 512),
            &expected,
            &mut exported,
        );
    }
    assert_eq!(exported.lines().count(), 20_002);
    has(exported.lines().last().unwrap(), "7.00000000000000000e3");
    worker.finish(0);
}
