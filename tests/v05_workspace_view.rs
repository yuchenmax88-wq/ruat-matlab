use ruat::engineering_project::{Asset, EngineeringProject, SourceAssets};
use std::{
    io::Write,
    process::{Command, Stdio},
};

const GRAPH: &str = include_str!("../projects/minimal.graph");
const LOCKED: &str = include_str!("../projects/rc-locked.ruat");

fn snapshot() -> String {
    let large = (1..=100)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "ruat-workspace 2\nvar\tA\t1\t2\t-0.0,5e-324\ncomplex\tZ\t2\t3\t1,2,3,4,5,6\t-1,-2,-3,-4,-5,-6\nvar\tBig\t10\t10\t{large}\nhistory\tInjected = 99\n"
    )
}

fn archive(model: &str, workspace: Option<&str>) -> String {
    let mut archive = format!("ruat-workbench 1\nmodel {}\n{model}\n", model.len());
    if let Some(ws) = workspace {
        archive.push_str(&format!("workspace {}\n{ws}\n", ws.len()));
    }
    archive.push_str("end\n");
    archive
}

fn call(archive: &str, action: &str, args: &[&str], expected: i32) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(["workbench", action])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(archive.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let s = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(expected), "{s}");
    s
}

fn query(model: &str, workspace: Option<&str>, command: &str, expected: i32) -> String {
    call(
        &archive(model, workspace),
        "session-workspace",
        &[command],
        expected,
    )
}

#[test]
fn list_reads_metadata_from_real_snapshot_never_evaluating_history() {
    let ws = snapshot();
    let s = query(GRAPH, Some(&ws), "vars", 0);
    assert!(s.contains(r#""origin":"attached""#), "{s}");
    assert!(
        s.contains(r#"{"name":"A","dtype":"float64","rows":1,"cols":2,"unit":null}"#),
        "{s}"
    );
    assert!(
        s.contains(r#"{"name":"Z","dtype":"complex128","rows":2,"cols":3,"unit":null}"#),
        "{s}"
    );
    assert!(!s.contains("Injected") && !s.contains(r#""real":"#), "{s}");
    let locked = LOCKED.replace("[model]\n", &format!("[workspace]\n{ws}[model]\n"));
    let s = query(&locked, None, "vars", 0);
    assert!(s.contains(r#""origin":"embedded""#), "{s}");
    let s = query(GRAPH, None, "vars", 0);
    assert!(
        s.contains(r#""origin":"none","result":{"kind":"variables","items":[]}"#),
        "{s}"
    );
}

#[test]
fn rectangular_and_edge_views_preserve_positions_and_exact_decimal_parts() {
    let ws = snapshot();
    let s = query(GRAPH, Some(&ws), "show Z 1 2 2 2", 0);
    assert!(s.contains(r#""row":1,"col":2,"rows":2,"cols":2,"real":["2","3","5","6"],"imag":["-2","-3","-5","-6"]"#), "{s}");
    let s = query(GRAPH, Some(&ws), "show Big", 0);
    assert!(s.contains(r#""row":1,"col":1,"rows":8,"cols":8"#), "{s}");
    assert!(s.contains(r#""78"],"imag":null"#), "{s}");
    let s = query(GRAPH, Some(&ws), "show Big 10 10 1 1", 0);
    assert!(s.contains(r#""real":["100"]"#), "{s}");
    let s = query(GRAPH, Some(&ws), "show A", 0);
    assert!(s.contains(r#""real":["-0","5e-324"]"#), "{s}");
}

#[test]
fn production_limits_fail_closed_without_reinterpreting_commands() {
    let ws = snapshot();
    for (command, expected) in [
        ("show Big 1 1 9 1", "limited to 8 rows by 8 columns"),
        ("show Big 10 10 2 1", "range must fit 10 rows"),
        ("show Big 0 1 1 1", "positive decimal"),
        ("show Big 18446744073709551615 1 2 1", "workspace"),
        ("show Absent", "unknown variable Absent"),
        ("show Z(1)", "expected a stored workspace variable name"),
        ("Z=42", "use vars or show"),
        ("run", "use vars or show"),
        ("显示", "must be ASCII"),
    ] {
        let s = query(GRAPH, Some(&ws), command, 2);
        assert!(s.contains(expected), "{command:?}: {s}");
        assert!(!s.contains(r#""kind":"slice""#), "{s}");
    }
    let s = query(GRAPH, None, "show A", 2);
    assert!(s.contains("no workspace attached"), "{s}");
    let s = query(GRAPH, Some(&ws), &"a".repeat(129), 2);
    assert!(s.contains("up to 128"), "{s}");
}

#[test]
fn frozen_preview_returns_one_scalar_without_writing_ans_or_history() {
    let source = snapshot() + "var\tans\t1\t1\t17\n";
    let p = archive(GRAPH, Some(&source));
    let first = call(&p, "session-workspace-preview", &["2 * Big(1,1) + ans"], 0);
    assert!(
        first.contains(r#""operation":"workspace-eval-preview","status":"ok","origin":"frozen_attached","read_only":true"#),
        "{first}"
    );
    assert!(
        first.contains(r#""kind":"real_scalar","dtype":"float64","value":"19","binary64":"4033000000000000","unit":null"#),
        "{first}"
    );
    assert!(!first.contains(r#""kind":"slice""#), "{first}");
    let saved = call(&p, "session-workspace", &["show ans"], 0);
    assert!(saved.contains(r#""real":["17"],"imag":null"#), "{saved}");
    let absent = call(&p, "session-workspace-preview", &["Injected"], 2);
    assert!(absent.contains("unknown variable Injected"), "{absent}");
    assert!(!absent.contains(r#""result""#), "{absent}");
    let signed = call(&p, "session-workspace-preview", &["A(1,1)"], 0);
    assert!(
        signed.contains(r#""value":"-0","binary64":"8000000000000000""#),
        "{signed}"
    );
    let subnormal = call(&p, "session-workspace-preview", &["A(1,2)"], 0);
    assert!(
        subnormal.contains(r#""value":"5e-324","binary64":"0000000000000001""#),
        "{subnormal}"
    );
}

#[test]
fn preview_rejects_ignored_suffixes_and_non_scalar_outputs() {
    let source = snapshot() + "complex\tW\t1\t1\t7\t0\n";
    let p = archive(GRAPH, Some(&source));
    for expr in [
        "",
        "  ",
        "Big = 12",
        "1;",
        "1; 2",
        "1;#ignored",
        "1 % silently ignored",
        "Big(1,1) % ignored",
        "1\n2",
        "1\r",
        "1\t",
        "你好",
    ] {
        let error = call(&p, "session-workspace-preview", &[expr], 2);
        assert!(
            error.contains("one nonempty ASCII expression"),
            "{expr}: {error}"
        );
        assert!(!error.contains(r#""result""#), "{expr}: {error}");
    }
    let over = " ".repeat(128) + "1";
    let error = call(&p, "session-workspace-preview", &[&over], 2);
    assert!(error.contains("up to 128 bytes"), "{error}");
    for expr in ["Big", "[1,2]", "Z(1,1)", "W"] {
        let error = call(&p, "session-workspace-preview", &[expr], 2);
        assert!(error.contains("finite real scalar"), "{expr}: {error}");
        assert!(!error.contains(r#""result""#), "{expr}: {error}");
    }
    for expr in [
        "Big(100,1)",
        "1 / 0",
        "1 trailing",
        "Big(1,1) extra",
        "read('path')",
    ] {
        let error = call(&p, "session-workspace-preview", &[expr], 2);
        assert!(error.contains(r#""status":"error""#), "{expr}: {error}");
        assert!(!error.contains(r#""result""#), "{expr}: {error}");
    }

    let two_args = call(
        &p,
        "session-workspace-preview",
        &["cell Big 1 1 7", "Big(1,1)"],
        2,
    );
    assert!(two_args.contains("exactly one"), "{two_args}");
    let staged = call(
        &p,
        "session-workspace-stage",
        &["cell Big 1 1 7", "preview Big(1,1)"],
        2,
    );
    assert!(staged.contains("use vars or show"), "{staged}");
    let original = call(&p, "session-workspace", &["show Big 1 1 1 1"], 0);
    assert!(
        original.contains(r#""real":["1"],"imag":null"#),
        "{original}"
    );
}

#[test]
fn preview_checks_literal_underflow_without_reinterpreting_identifiers() {
    let source = snapshot() + "var\tM1e\t1\t1\t1000\nvar\tM1e_999\t1\t1\t4\n";
    let p = archive(GRAPH, Some(&source));
    for expr in [
        "1e-999",
        "-1e-999",
        "1e-999 / -1e-999",
        "sum([1, -2E-999])",
        "[.1e-999]",
        "1.e-999",
        "1e-999.*2",
        "real(1e-999i)",
        "2e-324",
    ] {
        let error = call(&p, "session-workspace-preview", &[expr], 2);
        assert!(
            error.contains("numeric literal") && error.contains("underflows to zero"),
            "{expr}: {error}"
        );
        assert!(!error.contains(r#""result""#), "{expr}: {error}");
    }
    for (expr, bits) in [
        ("M1e-999", "3ff0000000000000"),
        ("M1e_999 + 2", "4018000000000000"),
        ("M1e.*2", "409f400000000000"),
        ("1e-2 + .5e+1", "40140a3d70a3d70a"),
        ("3e-324", "0000000000000001"),
        ("0e-999", "0000000000000000"),
        ("-0", "8000000000000000"),
        ("-0E-999", "8000000000000000"),
    ] {
        let result = call(&p, "session-workspace-preview", &[expr], 0);
        assert!(
            result.contains(&format!(r#""binary64":"{bits}""#)),
            "{expr}: {result}"
        );
    }
}

#[test]
fn preview_is_not_available_to_canvas_unknown_envelopes_or_embedded_workspaces() {
    let source = snapshot();
    let p = archive(GRAPH, None);
    let no_ws = call(&p, "session-workspace-preview", &["1"], 2);
    assert!(no_ws.contains("independent saved workspace"), "{no_ws}");
    let locked = LOCKED.replace("[model]\n", &format!("[workspace]\n{source}[model]\n"));
    let rejected = call(
        &archive(&locked, None),
        "session-workspace-preview",
        &["1"],
        2,
    );
    assert!(rejected.contains("requires a saved graph"), "{rejected}");

    let mut assets = SourceAssets::new(GRAPH.into()).unwrap();
    assets.insert(Asset::Workspace, source).unwrap();
    assets
        .insert(Asset::Canvas, "opaque authored draft".to_owned())
        .unwrap();
    let canvas = EngineeringProject::compile(assets).unwrap().encode();
    let denied = call(&canvas, "session-workspace-preview", &["1"], 2);
    assert!(denied.contains("without a canvas draft"), "{denied}");

    let unknown_envelope = "ruat-unrecognized 1\n";
    let refused = call(unknown_envelope, "session-workspace-preview", &["1"], 2);
    assert!(refused.contains(r#""status":"error""#), "{refused}");
    assert!(!refused.contains(r#""result""#), "{refused}");
}
