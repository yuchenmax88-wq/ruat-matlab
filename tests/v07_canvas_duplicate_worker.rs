//! Actual redirected native worker, no GUI and no alternate graph model.
use ruat::{graph_document::GraphDocument, report::quote};
use std::{
    fmt::Write as _,
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

const PID: &str = include_str!("v05_session_pid.graph");
const RESET: &str = "ruat-graph 1\ntime 0.1 0.6\nsolver rk4\
\nblock rate constant V/s 1\nblock x integrator V 0\nblock probe scope V\
\nwire rate x\nwire x probe\nevent trip x rising 0.25 0\n";

struct Wire {
    child: Child,
    out: BufReader<ChildStdout>,
    serial: u64,
}

impl Wire {
    fn new() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ruat"))
            .args(["workbench", "live-canvas"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            out,
            serial: 0,
        }
    }

    fn request(&mut self, body: &str, status: &str) -> String {
        self.serial += 1;
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "ruat-canvas/1 {} {}", self.serial, body.len()).unwrap();
        input.write_all(body.as_bytes()).unwrap();
        input.flush().unwrap();
        let mut header = String::new();
        let bytes = (&mut self.out).take(65).read_line(&mut header).unwrap();
        assert!((1..=64).contains(&bytes));
        let fields = header
            .strip_suffix('\n')
            .unwrap()
            .split(' ')
            .collect::<Vec<_>>();
        assert_eq!(fields.len(), 4);
        assert_eq!(fields[0], "ruat-canvas/1");
        assert_eq!(fields[1], self.serial.to_string());
        let size = fields[3].parse::<usize>().unwrap();
        assert_eq!(fields[3], size.to_string());
        assert!((1..=8 * 1024 * 1024).contains(&size));
        let mut bytes = vec![0; size];
        self.out.read_exact(&mut bytes).unwrap();
        let reply = String::from_utf8(bytes).unwrap();
        let head = body.split('\0').next().unwrap();
        assert_eq!(
            fields[2],
            status,
            "{head}: {}",
            &reply[..reply.floor_char_boundary(reply.len().min(512))]
        );
        reply
    }

    fn ok(&mut self, fields: &[&str]) -> String {
        self.request(&fields.join("\0"), "ok")
    }
    fn reject(&mut self, fields: &[&str], code: &str) {
        let reply = self.request(&fields.join("\0"), "error");
        marker(&reply, &format!(r#"{{"requestError":"{code}"#));
    }
    fn finish(mut self) {
        drop(self.child.stdin.take());
        let mut rest = Vec::new();
        self.out.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
        let mut error = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut error)
            .unwrap();
        assert!(error.is_empty(), "{error}");
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn marker(text: &str, token: &str) {
    assert!(
        text.contains(token),
        "{token}: {}",
        &text[..text.floor_char_boundary(text.len().min(512))]
    );
}

fn saved(source: &str) -> String {
    format!(r#"{{"text":{}}}"#, quote(source))
}

#[test]
fn native_copy_is_one_owned_edit_and_failures_keep_the_same_live_run_and_redo() {
    let mut left = Wire::new();
    let mut oracle = Wire::new();
    left.ok(&["load", PID]);
    oracle.ok(&["load", PID]);
    // The same graph with a pending redo entry; failed copy must not erase it.
    left.ok(&["move", "1", "42", "66", "16"]);
    left.ok(&["undo"]);
    let draft = left.ok(&["save"]);
    let baseline_doc = GraphDocument::import_graph(PID).unwrap().encode();
    assert_eq!(draft, saved(&baseline_doc));
    marker(&left.ok(&["snapshot"]), r#""redo":true"#);
    for command in ["live-new", "live-step", "live-resume"] {
        assert_eq!(left.ok(&[command]), oracle.ok(&[command]));
    }
    let running_state = left.ok(&["live-status"]);
    let running_page = left.ok(&["native-wave-page", "0", "512"]);
    left.reject(&["native-duplicate", "32", "-48", "3", "2"], "D_LIVE_BUSY");
    assert_eq!(left.ok(&["live-status"]), running_state);
    assert_eq!(left.ok(&["native-wave-page", "0", "512"]), running_page);
    assert_eq!(left.ok(&["live-advance"]), oracle.ok(&["live-advance"]));
    let paused = left.ok(&["live-pause"]);
    assert_eq!(paused, oracle.ok(&["live-pause"]));
    let paused_page = left.ok(&["native-wave-page", "0", "512"]);

    for fields in [
        vec!["native-duplicate"],
        vec!["native-duplicate", "0", "0"],
        vec!["native-duplicate", "+0", "0", "1"],
        vec!["native-duplicate", "0", "-0", "1"],
        vec!["native-duplicate", "01", "0", "1"],
        vec!["native-duplicate", "2147483648", "0", "1"],
        vec!["native-duplicate", "0", "-2147483649", "1"],
        vec!["native-duplicate", "0", "0", "0"],
        vec!["native-duplicate", "0", "0", "01"],
        vec!["native-duplicate", "0", "0", "4294967296"],
        vec!["native-duplicate", "0", "0", "12"],
        vec!["native-duplicate", "0", "0", "1", "1"],
        vec!["native-duplicate", "0", "0", "1", ""],
        vec!["native-duplicate", "0", "0", "１"],
    ] {
        left.reject(&fields, "D_DUPLICATE_SELECTION");
        assert_eq!(left.ok(&["live-status"]), paused);
        assert_eq!(left.ok(&["save"]), draft);
    }
    left.reject(&["native-duplicate", "-2147483648", "0", "1"], "D_POSITION");
    assert_eq!(left.ok(&["native-wave-page", "0", "512"]), paused_page);
    marker(&left.ok(&["snapshot"]), r#""redo":true"#);
    for command in ["live-resume", "live-advance", "live-pause"] {
        assert_eq!(left.ok(&[command]), oracle.ok(&[command]));
    }
    let other_paused = oracle.ok(&["live-status"]);
    let receipt = left.ok(&["native-duplicate", "32", "-48", "3", "2"]);
    assert_eq!(
        receipt,
        r#"{"schema":1,"nodes":[{"source":2,"copy":6},{"source":3,"copy":7}],"connections":[{"source":2,"copy":6}],"events":[],"omittedIncoming":[1,5],"omittedOutgoing":[3]}"#
    );
    left.reject(&["live-status"], "D_LIVE");
    left.reject(&["native-wave-page", "0", "1"], "D_RESULT");
    left.reject(&["export"], "G_MISSING");
    let state = left.ok(&["snapshot"]);
    marker(&state, r#""target":{"kind":"node","id":6}"#);
    marker(&state, r#""port":{"node":6,"side":"input","index":0}"#);
    marker(&state, r#""undo":true,"redo":false"#);
    let changed = left.ok(&["save"]);
    marker(&changed, "node 6 224 -48 error_copy sum V +-");
    marker(&changed, "connection 6 6 0 7 0");
    assert_eq!(oracle.ok(&["live-status"]), other_paused);
    assert_eq!(oracle.ok(&["save"]), draft);
    marker(&oracle.ok(&["live-step"]), r#""index":3"#);

    let undone = left.ok(&["undo"]);
    marker(&undone, r#""undo":false,"redo":true"#);
    assert_eq!(
        left.ok(&["save"]),
        saved(&baseline_doc.replace("next 6 6\n", "next 8 7\n"))
    );
    assert_eq!(left.ok(&["run"]), oracle.ok(&["run"]));
    assert!(
        left.ok(&["csv"]) == oracle.ok(&["csv"]),
        "all 15001 restored original samples"
    );
    let redone = left.ok(&["redo"]);
    marker(&redone, r#""port":{"node":6,"side":"input","index":0}"#);
    assert_eq!(left.ok(&["save"]), changed);
    left.reject(&["native-wave-page", "0", "1"], "D_RESULT");
    left.finish();
    oracle.finish();
}

#[test]
fn finished_result_survives_rejection_then_a_successful_event_copy_discards_it() {
    let mut worker = Wire::new();
    worker.ok(&["load", RESET]);
    worker.ok(&["live-new"]);
    worker.ok(&["live-resume"]);
    let mut cursor = String::new();
    for _ in 0..30 {
        cursor = worker.ok(&["live-advance"]);
        if cursor.contains(r#""status":"finished""#) {
            break;
        }
    }
    marker(&cursor, r#""status":"finished""#);
    worker.ok(&["native-live-seal"]);
    let old_result = worker.ok(&["native-wave-page", "0", "512"]);
    marker(&old_result, r#""phase":"result""#);
    let old_draft = worker.ok(&["save"]);
    worker.reject(&["native-duplicate", "1000001", "0", "1"], "D_POSITION");
    assert_eq!(worker.ok(&["native-wave-page", "0", "512"]), old_result);
    assert_eq!(worker.ok(&["save"]), old_draft);
    let ack = worker.ok(&["native-duplicate", "0", "96", "3", "2", "1"]);
    assert_eq!(
        ack,
        r#"{"schema":1,"nodes":[{"source":1,"copy":4},{"source":2,"copy":5},{"source":3,"copy":6}],"connections":[{"source":1,"copy":3},{"source":2,"copy":4}],"events":[{"source":"trip","copy":"trip_copy"}],"omittedIncoming":[],"omittedOutgoing":[]}"#
    );
    marker(&worker.ok(&["save"]), "event 5 trip_copy rising 0.25 0");
    worker.reject(&["csv"], "D_RESULT");
    worker.reject(&["native-wave-page", "0", "1"], "D_RESULT");
    let exported = worker.ok(&["export"]);
    marker(&exported, "event trip x rising 0.25 0");
    marker(&exported, "event trip_copy x_copy rising 0.25 0");
    worker.finish();
}

#[test]
fn unsupported_event_and_exhausted_identity_leave_pipe_recoverable_and_draft_unchanged() {
    let mut worker = Wire::new();
    let normal = GraphDocument::import_graph(RESET).unwrap().encode();
    let bad = normal.replace("trip rising 0.25 0", "trip rising external.0 0");
    assert_ne!(bad, normal);
    worker.ok(&["load", &bad]);
    worker.reject(&["native-duplicate", "0", "16", "2"], "D_DUPLICATE_EVENT");
    assert_eq!(worker.ok(&["save"]), saved(&bad));
    let exhausted = normal.replace("next 4 3", "next 4294967295 3");
    worker.ok(&["load", &exhausted]);
    worker.reject(&["native-duplicate", "0", "16", "1"], "D_ID");
    assert_eq!(worker.ok(&["save"]), saved(&exhausted));
    marker(&worker.ok(&["snapshot"]), r#""undo":false,"redo":false"#);
    worker.finish();
}

#[test]
fn full_512_ten_digit_selection_fits_bound_and_extra_fields_never_commit() {
    let mut strict = String::from("ruat-graph-document 1\nnext 4294967295 1\n");
    let mut request = String::from("native-duplicate\0-32\0-48");
    for id in (u32::MAX - 512)..u32::MAX {
        writeln!(strict, "node {id} 0 0 n{id} constant V 2").unwrap();
        write!(request, "\0{id}").unwrap();
    }
    assert!(request.len() > 5500 && request.len() < 6 * 1024);
    let mut worker = Wire::new();
    worker.ok(&["load", &strict]);
    let structured = worker.request(&request, "error");
    // The full set was parsed; this is the editor's item-limit rejection,
    // not a request encoding/selection limit error.
    marker(
        &structured,
        "D_LIMIT duplication exceeds a document item limit",
    );
    let too_many = worker.request(&(request.clone() + "\0" + "4294967295"), "error");
    marker(
        &too_many,
        "D_DUPLICATE_SELECTION at most 512 selected nodes",
    );
    let oversized = worker.request(&(request + &"\0".repeat(1024)), "error");
    marker(&oversized, "D_DUPLICATE_SELECTION command exceeds 6 KiB");
    assert_eq!(worker.ok(&["save"]), saved(&strict));
    worker.finish();
}
