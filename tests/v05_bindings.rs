use std::{
    io::Write,
    process::{Command, Stdio},
};

const LOCKED: &str = include_str!("v05_bindings_locked.ruat");
const LEGACY: &str = include_str!("../projects/rc.ruat");
const CATALOG: &str = include_str!("../data/catalog.tsv");
const GRAPH: &str = include_str!("../projects/minimal.graph");

fn inspect(model: &str, catalog: Option<&str>, offset: &str, exit: i32) -> String {
    let mut frame = format!("ruat-workbench 1\nmodel {}\n{model}\n", model.len());
    if let Some(c) = catalog {
        frame.push_str(&format!("catalog {}\n{c}\n", c.len()));
    }
    frame.push_str("end\n");
    let mut proc = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(["workbench", "session-bindings", offset])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    proc.stdin
        .take()
        .unwrap()
        .write_all(frame.as_bytes())
        .unwrap();
    let out = proc.wait_with_output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(exit), "{text}");
    assert!(text.len() <= 256 * 1024, "Unbounded binding response");
    text
}

#[test]
fn selected_inputs_keep_exact_versions_used_fields_and_review_limits() {
    let text = inspect(LOCKED, None, "0", 0);
    assert!(
        text.contains(r#""origin":"locked","offset":0,"limit":32,"total":5"#),
        "{text}"
    );
    assert!(text.contains(r#""alias":"Vin","input":"Supply","record":"Feed@2","value":"5","unit":"V","source":"电源清单 rev-A""#),"{text}");
    assert!(text.contains(r#""conditions":"25 C stabilized","review":"reviewed","severity":"notice","review_evidence":"provided","reviewer":"metrology group","evidence":"local check A-001","identity_verified":false"#),"{text}");
    assert!(
        text.contains(r#""record":"Filter@7","value":"1000","unit":"ohm""#),
        "{text}"
    );
    assert!(text.contains(r#""conditions":"25 C, small signal","review":"pending","severity":"caution","review_evidence":"not_reviewed","#),"{text}");
    assert!(text.contains(r#""conditions":"unqualified note","review":"reviewed","severity":"caution","review_evidence":"missing""#),"{text}");
    assert!(
        text.contains(r#""review":"demo","severity":"notice""#),
        "{text}"
    );
    assert!(
        !text.contains("Spare") && !text.contains("Feed@1"),
        "{text}"
    );
}

#[test]
fn legitimate_absence_legacy_sources_and_bounds_are_distinct() {
    let text = inspect(GRAPH, None, "0", 0);
    assert!(
        text.contains(r#""origin":"none","offset":0,"limit":32,"total":0,"items":[]"#),
        "{text}"
    );
    let text = inspect(LEGACY, Some(CATALOG), "0", 0);
    assert!(
        text.contains(r#""origin":"legacy-catalog""#)
            && text.contains(r#""record":null"#)
            && text.contains(r#""conditions":null,"review":null,"severity":"unknown""#),
        "{text}"
    );
    let catalog = CATALOG.replace(
        "1000\tohm\tideal-demo-v1",
        &format!("1000\tohm\t{}", "s".repeat(2048)),
    );
    let text = inspect(LEGACY, Some(&catalog), "0", 0);
    assert!(
        text.contains(r#""source":null,"source_state":"omitted_limit""#),
        "{text}"
    );
    for offset in ["-1", "1", "32", "999999999999999999999999999999"] {
        assert!(inspect(LOCKED, None, offset, 2).contains("page offset"));
    }
    let bad = LOCKED.replace("\treviewed\t电源清单", "\trejected\t电源清单");
    assert!(inspect(&bad, None, "0", 2).contains("rejected record Feed@2"));
    assert!(inspect("ruat 3\n", None, "0", 2).contains("unsupported model version"));
}

#[test]
fn pages_return_only_the_selected_range_without_deduplicating_model_uses() {
    let extra = (0..35)
        .map(|i| format!("use Vx{i:02} Supply\n"))
        .collect::<String>();
    let large = LOCKED.replace("state Vc", &format!("{extra}state Vc"));
    let first = inspect(&large, None, "0", 0);
    assert!(first.contains(r#""total":40"#));
    assert_eq!(first.matches(r#""alias":"#).count(), 32);
    assert!(first.contains("Vx26") && !first.contains("Vx27"));
    let second = inspect(&large, None, "32", 0);
    assert_eq!(second.matches(r#""alias":"#).count(), 8);
    assert!(second.contains("Vx27") && second.contains("Vx34") && !second.contains("Vx26"));
}
