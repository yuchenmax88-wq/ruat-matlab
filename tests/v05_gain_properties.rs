use ruat::{
    engineering_project::{Asset, EngineeringProject, SourceAssets},
    graph::{GRAPH_LIMIT, Graph},
};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

const BASE: &str = include_str!("../projects/minimal.graph");
const LOCKED: &str = include_str!("../projects/rc-locked.ruat");
const MIXED: &str = concat!(
    "\u{feff}# 初始 𠮷\r\n",
    "ruat-graph 1\r\n",
    "time 0.1 0.3\r\n",
    "block source constant V 2\r\n",
    "block other gain V 3 # 3 和 Gain\r\n",
    "  \tblock chosen\u{00a0}gain  V  3  # 旧值 3 / 𠮷\r\n",
    "block check scope V\r\n",
    "block selected scope V\r\n",
    "wire source other\r\n",
    "wire source chosen\r\n",
    "wire other check\r\n",
    "wire chosen selected\r\n",
);

fn project(source: &str) -> EngineeringProject {
    EngineeringProject::compile(SourceAssets::new(source.into()).unwrap()).unwrap()
}
fn request(p: &EngineeringProject, source: &str, args: &[&str]) -> Output {
    let archive = p.encode();
    let mut worker = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .arg("workbench")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = worker.stdin.take().unwrap();
    if matches!(args[0], "session-source" | "session-source-framed") {
        input.write_all(archive.as_bytes()).unwrap();
    } else {
        write!(input, "{}\n{archive}{source}", archive.len()).unwrap();
    }
    drop(input);
    worker.wait_with_output().unwrap()
}
fn text(out: Output, status: i32) -> String {
    let body = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(status), "{body}");
    body
}

#[test]
fn exact_parser_spans_preserve_crlf_bom_repeated_literals_and_all_other_bytes() {
    let rows = Graph::gain_parameters(MIXED).unwrap();
    assert_eq!(rows.len(), 2);
    let row = rows.iter().find(|r| r.id == "chosen").unwrap();
    assert_eq!(&MIXED[row.span.clone()], "3");
    let line = MIXED.lines().nth(5).unwrap();
    assert_eq!(row.line, 6);
    assert_eq!(line.chars().nth(row.column - 1), Some('3'));
    assert_eq!(
        (&row.unit[..], row.input.as_deref(), &row.output[..]),
        ("1", Some("V"), "V")
    );
    let patch = Graph::propose_gain_patch(MIXED, "chosen", "3", "4.25").unwrap();
    assert_eq!(patch.target, *row);
    let expected = MIXED.replace("V  3  # 旧值", "V  4.25  # 旧值");
    assert_eq!(patch.source.as_bytes(), expected.as_bytes());
    let waves = Graph::parse(&patch.source).unwrap().run().unwrap().waves;
    for channel in waves.channels() {
        let expected = match channel.name.as_str() {
            "selected" => 8.5,
            "check" => 6.,
            _ => panic!("wrong channel"),
        };
        assert_eq!(channel.unit, "V");
        assert_eq!(channel.values, vec![expected; 4]);
    }
}

#[test]
fn cli_rechecks_full_draft_and_rejects_wrong_or_nonrepresentable_literals() {
    let p = project(MIXED);
    let snapshot = p.encode();
    assert_eq!(text(request(&p, MIXED, &["session-source"]), 0), MIXED);
    assert_eq!(
        text(request(&p, MIXED, &["session-source-framed"]), 0),
        format!("ruat-source 1\n{MIXED}")
    );
    let list = text(request(&p, MIXED, &["session-gains"]), 0);
    assert!(list.contains(r#""operation":"graph-gains","status":"ok","editable":true"#));
    assert!(
        list.contains(
            r#""id":"chosen","literal":"3","unit":"1","output_unit":"V","input_unit":"V""#
        )
    );
    assert!(!list.contains(r#""id":"source""#));
    let approve = ["session-gain-edit", "chosen", "3", "4.25"];
    let edit = text(request(&p, MIXED, &approve), 0);
    assert!(edit.contains(r#""replacement":"4.25","changed":true"#));
    assert_eq!(p.encode(), snapshot);
    let no_op = ["session-gain-edit", "chosen", "3", "3"];
    assert!(text(request(&p, MIXED, &no_op), 0).contains(r#""changed":false"#));
    for value in [
        "NaN",
        "+inf",
        "1e309",
        "1e-999",
        "2+3",
        "0,5",
        "x",
        "4 #comment",
        "4\nwire bad bad",
        " 4",
        "",
    ] {
        assert!(
            text(
                request(&p, MIXED, &["session-gain-edit", "chosen", "3", value]),
                2
            )
            .contains(r#""status":"invalid""#),
            "{value}"
        );
    }
    for id in ["source", "missing"] {
        assert!(
            text(request(&p, MIXED, &["session-gain-edit", id, "3", "4"]), 2)
                .contains("not a supported Gain block")
        );
    }
    assert!(
        text(
            request(&p, MIXED, &["session-gain-edit", "chosen", "2", "4"]),
            2
        )
        .contains("stale")
    );
    let invalid = MIXED.replace("wire source chosen", "wire missing chosen");
    assert!(text(request(&p, &invalid, &approve), 2).contains("unknown block missing"));
    let duplicate = format!("{MIXED}block chosen gain V 3\n");
    assert!(text(request(&p, &duplicate, &["session-gains"]), 2).contains("duplicate block"));
    let long = format!("{MIXED}#{}", "a".repeat(GRAPH_LIMIT));
    assert!(text(request(&p, &long, &["session-gains"]), 2).contains("graph too large"));
}

#[test]
fn declared_factor_and_ports_are_not_guessed_and_candidate_conversion_is_validated() {
    let scaled = BASE.replace("gain V 3", "gain V 3 kV/V V");
    let p = project(&scaled);
    let list = text(request(&p, &scaled, &["session-gains"]), 0);
    assert!(list.contains(r#""unit":"kV/V","output_unit":"V","input_unit":"V""#));
    let pathological = text(
        request(&p, &scaled, &["session-gain-edit", "triple", "3", "1e308"]),
        2,
    );
    assert!(
        pathological.contains("unit conversion out of range"),
        "{pathological}"
    );
    let no_input = BASE.replace("gain V 3", "gain V 3 kV/V");
    let p = project(&no_input);
    let list = text(request(&p, &no_input, &["session-gains"]), 0);
    assert!(list.contains(r#""unit":"kV/V","output_unit":"V","input_unit":null"#));
    let too_narrow = BASE.replace("gain V 3", "gain V 1e-999");
    let p = project(&too_narrow);
    let list = text(request(&p, &too_narrow, &["session-gains"]), 0);
    assert!(list.contains(r#""literal":"1e-999""#) && list.contains(r#""editable":false"#));
    assert!(
        text(
            request(
                &p,
                &too_narrow,
                &["session-gain-edit", "triple", "1e-999", "4"]
            ),
            2
        )
        .contains("unsupported Gain literal")
    );
}

#[test]
fn canvas_and_pinned_references_are_read_only_and_equations_are_not_gain_graphs() {
    let mut canvas = SourceAssets::new(BASE.into()).unwrap();
    canvas
        .insert(Asset::Canvas, "opaque authored draft".into())
        .unwrap();
    let mut reference = SourceAssets::new(BASE.into()).unwrap();
    reference
        .insert(
            Asset::Reference,
            "time_s,y_V\n0,6\n0.1,6\n0.2,6\n0.3,6\n".into(),
        )
        .unwrap();
    reference.insert(Asset::Evidence, "ruat-reference 1\nsource Constant gain\nrevision ideal-v1\nconditions 2V times 3\ntolerance y 1e-12 0\n".into()).unwrap();
    for (assets, reason) in [
        (canvas, "attached canvas"),
        (reference, "fixed comparison reference"),
    ] {
        let p = EngineeringProject::compile(assets).unwrap();
        let before = p.encode();
        let list = text(request(&p, BASE, &["session-gains"]), 0);
        assert!(list.contains(r#""editable":false"#) && list.contains(reason));
        let edit = text(
            request(&p, BASE, &["session-gain-edit", "triple", "3", "4"]),
            2,
        );
        assert!(edit.contains(reason));
        assert_eq!(p.encode(), before);
    }
    assert!(
        text(request(&project(LOCKED), LOCKED, &["session-gains"]), 2)
            .contains("valid signal graph")
    );
}
