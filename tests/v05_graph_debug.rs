use ruat::graph::Graph;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

const MIXED: &str = include_str!("v05_session_multirate.graph");

struct Worker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Worker {
    fn new() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ruat"))
            .args(["workbench", "live-graph"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }
    fn load(&mut self, source: &str) -> String {
        write!(self.input, "{}\n{source}", source.len()).unwrap();
        self.reply()
    }
    fn reply(&mut self) -> String {
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        assert!(line.len() < 32768);
        line
    }
    fn command(&mut self, line: &str) -> String {
        writeln!(self.input, "{line}").unwrap();
        self.reply()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn true_step_pause_continue_and_all_committed_values_match_monolithic_engine() {
    let expected = Graph::parse(MIXED).unwrap().run().unwrap();
    let mut w = Worker::new();
    let initial = w.load(MIXED);
    assert!(initial.contains(r#""status":"paused""#) && initial.contains(r#""boundary":null"#));
    let first = w.command("step");
    assert!(first.contains(r#""status":"paused""#) && first.contains(r#""index":0,"time_s":"0""#));
    assert_eq!(
        w.command("advance 16"),
        first,
        "Paused session must not progress."
    );
    assert!(w.command("resume").contains(r#""status":"running""#));
    let batch = w.command("advance 4");
    assert!(batch.contains(r#""index":4,"#), "{batch}");
    let paused = w.command("pause");
    assert!(paused.contains(r#""status":"paused""#) && paused.contains(r#""index":4,"#));
    assert_eq!(w.command("status"), paused);
    assert!(w.command("step").contains(r#""index":5,"#));
    w.command("resume");
    let mut final_reply = String::new();
    for _ in 0..8 {
        final_reply = w.command("advance 16");
        if final_reply.contains(r#""status":"finished""#) {
            break;
        }
    }
    assert!(
        final_reply.contains(r#""status":"finished""#)
            && final_reply.contains(r#""index":30,"#)
            && final_reply.contains(r#""event_count":8"#),
        "{final_reply}"
    );
    for (i, t) in expected.waves.time().iter().enumerate() {
        let actual = w.command(&format!("sample {i}"));
        assert!(
            actual.contains(&format!(r#""index":{i},"time_s":"{t}""#)),
            "{actual}"
        );
        for c in expected.waves.channels() {
            assert!(
                actual.contains(&format!(
                    r#"{{"name":"{}","unit":"{}","value":"{}"}}"#,
                    c.name, c.unit, c.values[i]
                )),
                "{actual}"
            );
        }
    }
    w.input.write_all(b"quit\n").unwrap();
    w.input.flush().unwrap();
    assert!(w.child.wait().unwrap().success());
}

#[test]
fn invalid_source_and_unsupported_or_over_limit_commands_do_not_evaluate() {
    let mut w = Worker::new();
    assert!(w.load("ruat 1\n").contains("expected ruat-graph 1"));
    assert_eq!(w.child.wait().unwrap().code(), Some(2));
    let mut w = Worker::new();
    w.input.write_all(b"262145\n").unwrap();
    assert!(w.reply().contains("256 KiB"));
    assert_eq!(w.child.wait().unwrap().code(), Some(2));
    let mut w = Worker::new();
    w.load(MIXED);
    assert!(w.command("advance 17").contains("16 committed boundaries"));
    assert_eq!(w.child.wait().unwrap().code(), Some(2));
    let mut w = Worker::new();
    w.load(MIXED);
    assert!(w.command("sample 0").contains("not committed"));
    assert_eq!(w.child.wait().unwrap().code(), Some(2));
}
