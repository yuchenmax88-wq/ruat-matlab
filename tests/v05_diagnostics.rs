use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

const GRAPH: &str = "ruat-graph 1\ntime 1 1\nblock x constant V 1\nblock y scope V\nwire x y";

fn check(source: &str, asset: Option<(&str, &str)>) -> Output {
    check_against(GRAPH, source, asset)
}

fn check_against(base: &str, source: &str, asset: Option<(&str, &str)>) -> Output {
    let mut archive = format!("ruat-workbench 1\nmodel {}\n{base}\n", base.len());
    if let Some((kind, data)) = asset {
        archive.push_str(&format!("{kind} {}\n{data}\n", data.len()));
    }
    archive.push_str("end\n");
    let mut child = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(["workbench", "session-check"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        child.stdin.take().unwrap(),
        "{}\n{archive}{source}",
        archive.len()
    )
    .unwrap();
    child.wait_with_output().unwrap()
}

fn body(out: Output, status: i32) -> String {
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        out.status.code(),
        Some(status),
        "stdout: {stdout} stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    stdout
}

#[test]
fn exact_graph_wire_positions_survive_bom_unicode_crlf_lf_and_missing_newline() {
    // Original physical line 6 counts Unicode comments and blank lines.
    // Leading U+2003 is one scalar but three UTF-8 bytes. End 'x' is also
    // present as the source block; the failure is in the *receiver* port.
    let base = "\u{feff}# 电气与𠮷\nruat-graph 1\r\n\n time 1 1\r\nblock x constant V 1\r\n\u{2003}wire x x.9";
    let s = body(check(base, None), 2);
    assert!(s.contains(r#""line":6,"column":9"#), "{s}");
    assert!(s.contains("invalid input"), "{s}");
    let s = body(check(&base.replace("x x.9", "z x.9"), None), 2);
    assert!(s.contains(r#""line":6,"column":7"#), "{s}");
    assert!(s.contains("unknown block"), "{s}");
}

#[test]
fn moved_time_token_has_an_exact_graph_column() {
    let s = body(check("ruat-graph 1\n\t  time 1 time", None), 2);
    assert!(s.contains(r#""line":2,"column":11"#), "{s}");
    assert!(s.contains("expected finite number"), "{s}");
}

#[test]
fn validation_never_simulates_and_does_not_guess_missing_or_nested_positions() {
    let prefix = "ruat-graph 1\ntime 1 1\nblock x constant V 1\nblock y scope V\n";
    let s = body(check(&format!("{prefix}wire x y"), None), 0);
    assert!(s.contains(r#""status":"ok","diagnostic":null"#), "{s}");
    let s = body(check(prefix, None), 2);
    assert!(s.contains(r#""line":null,"column":null"#), "{s}");
    assert!(s.contains("unconnected input"), "{s}");
    let s = body(check(&format!("{prefix}wire x y unexpected"), None), 2);
    assert!(s.contains(r#""line":5,"column":null"#), "{s}");
    let s = body(check("not a RUAT model", None), 2);
    assert!(s.contains(r#""line":null,"column":null"#), "{s}");
    assert!(s.contains("unsupported model version"), "{s}");
}

#[test]
fn attached_canvas_draft_does_not_erase_check_contract_or_grant_save_permission() {
    let source = "ruat-graph 1\ntime 1 1\nblock x constant V 5\nblock y scope V\nwire x y";
    let s = body(check(source, Some(("canvas", "opaque existing draft"))), 0);
    assert!(s.contains(r#""status":"ok""#), "{s}");
}

#[test]
fn equation_position_is_only_exposed_for_the_outer_legacy_source() {
    let base = include_str!("../projects/rc.ruat");
    let catalog = include_str!("../data/catalog.tsv");
    let draft = base.replace("trace Vc V", "trace missing V");
    let s = body(check_against(base, &draft, Some(("catalog", catalog))), 2);
    assert!(s.contains(r#""line":10,"column":null"#), "{s}");
    assert!(s.contains("unknown variable missing"), "{s}");

    let base = include_str!("../projects/rc-locked.ruat");
    let draft = base.replace("trace Vc V", "trace missing V");
    let s = body(check_against(base, &draft, None), 2);
    assert!(s.contains(r#""line":null,"column":null"#), "{s}");
    // The nested engine detail retains its own line, which is not the
    // correct outer-editor position. The structured location makes this clear.
    assert!(s.contains("line 10: unknown variable missing"), "{s}");
}

#[test]
fn compile_only_check_does_not_run_the_graph() {
    let graph = "ruat-graph 1\ntime 1 1\nblock x constant V 1e308\nblock g gain V 1e308\nblock y scope V\nwire x g\nwire g y";
    let compiled = ruat::graph::Graph::parse(graph).unwrap();
    assert!(
        compiled.run().is_err(),
        "The independent runtime must overflow."
    );
    let s = body(check(graph, None), 0);
    assert!(s.contains(r#""status":"ok","diagnostic":null"#), "{s}");
}
