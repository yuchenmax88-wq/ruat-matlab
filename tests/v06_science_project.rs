use ruat::{
    data::{Origin, ProjectionOptions, ScienceCapture, ScienceCaptureOptions},
    engineering_project::{
        Asset, EngineeringProject, MAX_BYTES, MAX_SCIENCE_PROJECT_BYTES, ReferenceStatus,
        SCIENCE_PROJECT_HEADER, ScienceProject, SourceAssets,
    },
};

const WIDE: &[u8] = include_bytes!("v06_legacy_native_wide.csv");
const MODEL: &str = "\u{feff}# 原始模型，保留 CRLF。\r\nruat-graph 1\r\n\r\ntime 0.25 0.75\r\nblock target constant V 2\r\nblock gain gain V 3\r\nblock output scope V\r\nwire target gain\r\nwire gain.0 output.0\r\n";
const VIEW: &str = "{\"opaque\":\"file:/not/an/input\",\"format\":9}\r\n";
const OPAQUE_CANVAS: &str = "ruat-graph-document 9\nnext 1 1\n";
const WORKSPACE: &str = "ruat-workspace 1\r\nvar\tx\t1\t1\t2\r\n";
const REFERENCE: &str = "time_s,output_V\r\n0,6\r\n0.25,6\r\n0.5,6\r\n0.75,6\r\n";
const EVIDENCE: &str = "ruat-reference 1\nsource Independent gain identity\nrevision fixture-v1\nconditions 2 V multiplied by 3\ntolerance output 1e-12 0\n";

fn capture() -> ScienceCapture {
    from_csv(WIDE)
}

fn from_csv(csv: &[u8]) -> ScienceCapture {
    ScienceCapture::capture(
        csv,
        ScienceCaptureOptions {
            first_row: 10,
            last_row: 68,
            default_offset: Some("+08:00"),
            unit: "degC",
            projection: ProjectionOptions {
                max_gap_s: Some(6.),
                accepted_range: Some((0., 100.)),
            },
        },
    )
    .unwrap()
}

fn refuse<T>(result: ruat::Result<T>, code: &str) {
    match result {
        Ok(_) => panic!("unexpected successful open: {code}"),
        Err(desc) => assert!(desc.starts_with(code), "{desc}"),
    }
}

fn wire(science: &[u8], engineering: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "{SCIENCE_PROJECT_HEADER}\nscience {}\nengineering {}\n\n",
        science.len(),
        engineering.len(),
    )
    .into_bytes();
    out.extend_from_slice(science);
    out.extend_from_slice(engineering);
    out
}

// Deliberately valid but not the canonical SourceAssets encoding: preserve
// original order and decimal padding in addition to the body bytes.
fn legacy_envelope(assets: &[(&str, &str)]) -> String {
    let mut out = "ruat-workbench 1\n".to_owned();
    for (role, raw) in assets {
        out.push_str(&format!("{role} {:08}\n{raw}\n", raw.len()));
    }
    out.push_str("end\n");
    out
}

fn with_graph(model: &str, canvas: &str) -> String {
    legacy_envelope(&[
        ("view", VIEW),
        ("evidence", EVIDENCE),
        ("workspace", WORKSPACE),
        ("reference", REFERENCE),
        ("canvas", canvas),
        ("model", model),
    ])
}

fn same_fiber(before: &ScienceCapture, after: &ScienceCapture) {
    assert_eq!(before.options(), after.options());
    assert_eq!(before.header_bytes(), after.header_bytes());
    assert_eq!(before.selected_bytes(), after.selected_bytes());
    let (a, ap) = before.replay().unwrap();
    let (b, bp) = after.replay().unwrap();
    assert_eq!(a.observations(), b.observations());
    assert_eq!(a.timestamp_sources(), b.timestamp_sources());
    assert_eq!(ap, bp);
    let mut totals = [0; 4];
    for (left, right) in ap.series.iter().zip(bp.series) {
        assert_eq!(left.source_row, right.source_row);
        assert_eq!(left.distance_m.to_bits(), right.distance_m.to_bits());
        assert_eq!(left.cells.len(), 4);
        for (l, r) in left.cells.iter().zip(right.cells) {
            totals[match l.origin {
                Origin::Observed => 0,
                Origin::Suspect => 1,
                Origin::Linear { .. } => 2,
                Origin::Missing => 3,
                Origin::Unsampled => panic!("unexpected resampling"),
            }] += 1;
            assert_eq!(l.original.map(f64::to_bits), r.original.map(f64::to_bits));
            assert_eq!(l.value.map(f64::to_bits), r.value.map(f64::to_bits));
        }
    }
    assert_eq!(totals, [229, 1, 1, 5]);
}

#[test]
fn science_only_works_after_moving_bytes_to_an_independent_buffer() {
    let first = ScienceProject::from_capture(capture(), None).unwrap();
    assert!(first.engineering().unwrap().is_none());
    assert!(first.engineering_bytes().is_none());
    let original = first.encode().unwrap();
    assert!(original.starts_with(b"ruat-science-project 1\n"));
    assert_eq!(original, wire(&capture().encode(), b""));
    drop(first);

    // Only byte transport and reopen: no original CSV or model file handle
    // participates in Decode or Replay, not a native-process/file-move test.
    let mut transport = b"unrelated receiver allocation prefix".to_vec();
    let offset = transport.len();
    transport.extend_from_slice(&original);
    drop(original);
    let reopened = ScienceProject::decode(&transport[offset..]).unwrap();
    let (_, p) = reopened.capture().replay().unwrap();
    assert!(reopened.engineering().unwrap().is_none());
    assert_eq!(
        p.times_s,
        [1797263998., 1797264000., 1797264003., 1797264005.]
    );
    assert_eq!(p.series.len(), 59);
    let a = p.series.iter().find(|s| s.source_row == Some(20)).unwrap();
    assert_eq!(a.cells[1].value, Some(32.));
    assert_eq!(a.cells[1].original, None);
    assert_eq!(
        a.cells[1].origin,
        Origin::Linear {
            left_s: 1797263998.,
            right_s: 1797264003.
        }
    );
}

#[test]
fn embedded_v1_retains_exact_bytes_and_no_reference_is_detached() {
    // V0.6 deliberately preserves these optional assets without interpreting
    // any newer editable-layout format, whether recognized by later releases or not.
    for canvas in ["ruat-graph-document 1\nnext 1 1\n", OPAQUE_CANVAS] {
        let nested = with_graph(MODEL, canvas);
        let old = EngineeringProject::open(&nested).unwrap();
        assert_ne!(old.encode(), nested);
        let expected = nested.as_bytes().to_vec();
        let frozen = ScienceProject::from_capture(capture(), Some(nested.as_bytes())).unwrap();
        let transferred = frozen.encode().unwrap();
        assert_eq!(transferred, wire(&capture().encode(), &expected));
        drop(frozen);
        drop(nested);
        let opened = ScienceProject::decode(&transferred).unwrap();
        assert_eq!(opened.engineering_bytes(), Some(expected.as_slice()));
        assert_eq!(opened.encode().unwrap(), transferred);
        same_fiber(&capture(), opened.capture());
        let p = opened.engineering().unwrap().unwrap();
        for (asset, bytes) in [
            (Asset::Model, MODEL),
            (Asset::Canvas, canvas),
            (Asset::View, VIEW),
            (Asset::Workspace, WORKSPACE),
            (Asset::Reference, REFERENCE),
            (Asset::Evidence, EVIDENCE),
        ] {
            assert_eq!(p.assets().get(asset), Some(bytes), "{asset:?}");
        }
        assert_eq!(
            p.workspace().unwrap().numeric("x").unwrap().real()[(0, 0)],
            2.
        );
        let run = p.run().unwrap();
        assert_eq!(run.exit(), 0);
        assert_eq!(run.independent.status, ReferenceStatus::Pass);
        assert_eq!(run.waves.channels()[0].values, [6.; 4]);
    }
}

#[test]
fn changed_numeric_result_does_not_relabel_existing_evidence() {
    let model = MODEL.replace("constant V 2", "constant V 2.5");
    let inner = with_graph(&model, OPAQUE_CANVAS);
    let wrapped = ScienceProject::from_capture(capture(), Some(inner.as_bytes())).unwrap();
    let bytes = wrapped.encode().unwrap();
    let again = ScienceProject::decode(&bytes).unwrap();
    let p = again.engineering().unwrap().unwrap();
    let run = p.run().unwrap();
    assert_eq!(run.waves.channels()[0].values, [7.5; 4]);
    assert_eq!(p.assets().get(Asset::Evidence), Some(EVIDENCE));
    assert_eq!(p.assets().get(Asset::Reference), Some(REFERENCE));
    assert_eq!(run.exit(), 1);
    assert_eq!(run.independent.status, ReferenceStatus::Fail);
}

#[test]
fn sources_have_no_implicit_paths_and_opaque_bytes_are_not_interpreted() {
    let source = WIDE.split_inclusive(|&x| x == b'\n').collect::<Vec<_>>();
    let mut other = source[..3].concat();
    for _ in 4..=9 {
        other.extend_from_slice(b"unselected,U:\\synthetic\\private-file.csv\n");
    }
    other.extend_from_slice(&source[9..68].concat());
    other.extend_from_slice(b"after,../not-an-attachment.csv");
    let p = ScienceProject::from_capture(from_csv(&other), None).unwrap();
    let bytes = p.encode().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains("private-file"));
    assert!(!text.contains("not-an-attachment"));
    assert_eq!(
        bytes,
        ScienceProject::from_capture(capture(), None)
            .unwrap()
            .encode()
            .unwrap()
    );
    // A caller who expressly supplies a legacy archive retains its own
    // original content, including caller-authored private text in assets.
    // The wrapper must not treat any such preexisting string as a file path.
    let inner = legacy_envelope(&[("model", MODEL), ("view", VIEW)]);
    let p = ScienceProject::from_capture(capture(), Some(inner.as_bytes())).unwrap();
    assert_eq!(p.engineering_bytes(), Some(inner.as_bytes()));
    assert_eq!(
        p.engineering().unwrap().unwrap().assets().get(Asset::View),
        Some(VIEW)
    );
}

#[test]
fn legacy_entry_cannot_open_our_outer_format_and_no_fallback_is_attempted() {
    let inner = legacy_envelope(&[("model", MODEL)]);
    let p = ScienceProject::from_capture(capture(), Some(inner.as_bytes())).unwrap();
    let wrapper = p.encode().unwrap();
    refuse(
        EngineeringProject::open(std::str::from_utf8(&wrapper).unwrap()),
        "unsupported workbench project format",
    );
    refuse(
        ScienceProject::decode(inner.as_bytes()),
        "P_SCIENCE_PROJECT_VERSION",
    );
    refuse(
        ScienceProject::decode(&wire(&capture().encode(), &wrapper)),
        "P_SCIENCE_PROJECT_ENGINEERING",
    );
    refuse(
        ScienceProject::from_capture(capture(), Some(&wrapper)),
        "P_SCIENCE_PROJECT_ENGINEERING",
    );
    refuse(
        ScienceProject::from_capture(capture(), Some(MODEL.as_bytes())),
        "P_SCIENCE_PROJECT_ENGINEERING",
    );
    refuse(
        ScienceProject::from_capture(capture(), Some(&[])),
        "P_SCIENCE_PROJECT_ENGINEERING",
    );
    refuse(
        ScienceProject::from_capture(capture(), Some(b"ruat-workbench 2\nend\n")),
        "P_SCIENCE_PROJECT_ENGINEERING",
    );
    refuse(
        ScienceProject::from_capture(capture(), Some(b"ruat-workbench 1\n\xff")),
        "P_SCIENCE_PROJECT_ENGINEERING",
    );
    refuse(
        ScienceProject::from_capture(capture(), Some(b"ruat-workbench 1\nend\n")),
        "P_SCIENCE_PROJECT_ENGINEERING missing model",
    );
}

#[test]
fn rejects_invalid_v1_contents_instead_of_detaching_any_assets() {
    let absent_evidence = legacy_envelope(&[("model", MODEL), ("reference", REFERENCE)]);
    let invalid_model = legacy_envelope(&[("model", "ruat-graph 1\nbogus\n")]);
    let unknown_asset = legacy_envelope(&[("model", MODEL), ("unknown", "data")]);
    let duplicate_view = legacy_envelope(&[("model", MODEL), ("view", VIEW), ("view", "other")]);
    let trailing = format!("{}x", legacy_envelope(&[("model", MODEL)]));
    for old in [
        &absent_evidence,
        &invalid_model,
        &unknown_asset,
        &duplicate_view,
        &trailing,
    ] {
        refuse(
            ScienceProject::decode(&wire(&capture().encode(), old.as_bytes())),
            "P_SCIENCE_PROJECT_ENGINEERING",
        );
    }
    let p = SourceAssets::decode(&legacy_envelope(&[("model", MODEL), ("view", VIEW)])).unwrap();
    assert_eq!(p.get(Asset::View), Some(VIEW));
}

#[test]
fn strict_outer_length_schema_and_combined_budget_without_a_large_allocation() {
    let c = capture().encode();
    assert_eq!(MAX_SCIENCE_PROJECT_BYTES, MAX_BYTES);
    let lead = format!(
        "{SCIENCE_PROJECT_HEADER}\nscience {}\nengineering ",
        c.len()
    );
    let full = wire(&c, b"");
    let mut trailing = full.clone();
    trailing.push(b'\n');
    refuse(ScienceProject::decode(&trailing), "P_SCIENCE_PROJECT_FRAME");
    refuse(
        ScienceProject::decode(&full[..full.len() - 1]),
        "P_SCIENCE_PROJECT_FRAME",
    );
    refuse(
        ScienceProject::decode(&wire(b"", b"")),
        "P_SCIENCE_PROJECT_FRAME",
    );
    refuse(
        ScienceProject::decode(&wire(b"ruat-science-capture 2\n", b"")),
        "P_SCIENCE_VERSION",
    );
    for payload in [
        format!("{lead}00\n\n"),
        format!("{lead}+0\n\n"),
        format!("{lead}18446744073709551616\n\n"),
        format!("{lead}0\nengineering 0\n\n"),
        format!("{lead}0\nother 0\n\n"),
        format!("{lead}0\n"),
    ] {
        refuse(
            ScienceProject::decode(payload.as_bytes()),
            "P_SCIENCE_PROJECT_FRAME",
        );
    }
    let huge_declared = format!("{lead}{}\n\n", MAX_SCIENCE_PROJECT_BYTES - 1);
    assert!(huge_declared.len() < 80);
    refuse(
        ScienceProject::decode(huge_declared.as_bytes()),
        "P_SCIENCE_PROJECT_LIMIT",
    );
    let unknown = String::from_utf8(full).unwrap().replacen(
        "ruat-science-project 1",
        "ruat-science-project 2",
        1,
    );
    refuse(
        ScienceProject::decode(unknown.as_bytes()),
        "P_SCIENCE_PROJECT_VERSION",
    );
}
