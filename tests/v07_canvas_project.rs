use ruat::{
    engineering_project::{Asset, CanvasCheck, EngineeringProject, ReferenceStatus, SourceAssets},
    graph_document::{DOCUMENT_LIMIT, Edit, Editor, GraphDocument, NodeId, PortId, Position},
};

const MODEL: &str = "\u{feff}# 原始信号源，不被画布重写。\r\nruat-graph 1\r\n\r\ntime 0.25 0.75\r\nblock target constant V 2\r\nblock gain gain V 3\r\nblock output scope V\r\nwire target gain\r\nwire gain.0 output.0\r\n";
const WORKSPACE: &str = "ruat-workspace 1\r\nvar\tx\t1\t1\t2\r\n";
const VIEW: &str = "{\"note\":\"原始视图\"}\r\n";
const REFERENCE: &str = "time_s,output_V\n0,6\n0.25,6\n0.5,6\n0.75,6\n";
const EVIDENCE: &str = "ruat-reference 1\nsource Independent constant gain identity\nrevision fixture-v1\nconditions 2 V multiplied by 3\ntolerance output 1e-12 0\n";

fn project(raw_canvas: Option<&str>, pinned: bool) -> EngineeringProject {
    let mut assets = SourceAssets::new(MODEL.into()).unwrap();
    assets.insert(Asset::Workspace, WORKSPACE.into()).unwrap();
    assets.insert(Asset::View, VIEW.into()).unwrap();
    if pinned {
        assets.insert(Asset::Reference, REFERENCE.into()).unwrap();
        assets.insert(Asset::Evidence, EVIDENCE.into()).unwrap();
    }
    if let Some(raw) = raw_canvas {
        assets.insert(Asset::Canvas, raw.into()).unwrap();
    }
    EngineeringProject::compile(assets).unwrap()
}

fn canvas() -> GraphDocument {
    GraphDocument::import_graph(MODEL).unwrap()
}

fn apply(edit: Edit) -> GraphDocument {
    let mut editor = Editor::new(canvas());
    editor.apply(edit).unwrap();
    editor.into_document()
}

fn gain(value: &str) -> GraphDocument {
    apply(Edit::ConfigureNode {
        id: NodeId(2),
        unit: "V".into(),
        args: vec![value.into()],
    })
}

fn patch_error(result: ruat::Result<EngineeringProject>, prefix: &str) {
    match result {
        Ok(_) => panic!("should refuse {prefix}"),
        Err(problem) => assert!(problem.starts_with(prefix), "{problem}"),
    }
}

fn same_asset(a: &EngineeringProject, b: &EngineeringProject, kind: Asset) {
    assert_eq!(a.assets().get(kind), b.assets().get(kind), "{kind:?}");
}

#[test]
fn layout_change_keeps_original_bytes_evidence_and_all_other_assets() {
    let p = project(None, true);
    assert_eq!(p.canvas_check(), CanvasCheck::Absent);
    let mut editor = Editor::new(canvas());
    editor
        .apply(Edit::AddNode {
            name: "transient".into(),
            kind: "constant".into(),
            unit: "V".into(),
            args: vec!["0".into()],
            position: Position { x: 32, y: 160 },
        })
        .unwrap();
    assert!(editor.undo()); // next_node does not rewind
    editor
        .apply(Edit::MoveNode {
            id: NodeId(2),
            position: Position { x: -16, y: 80 },
        })
        .unwrap();
    let moved = editor.into_document();
    let initial = canvas();
    assert_ne!(initial, moved);
    assert_ne!(initial.encode(), moved.encode());
    assert_ne!(
        initial.encode().lines().nth(1),
        moved.encode().lines().nth(1)
    );
    assert_eq!(
        initial.export_graph().unwrap(),
        moved.export_graph().unwrap()
    );

    let first = p.with_canvas(&initial, false).unwrap();
    for original in [&p, &first] {
        for detach in [false, true] {
            let result = original.with_canvas(&moved, detach).unwrap();
            let reopened = EngineeringProject::open(&result.encode()).unwrap();
            assert_eq!(reopened.canvas_check(), CanvasCheck::Matched);
            assert_eq!(reopened.source().as_bytes(), MODEL.as_bytes());
            assert_eq!(
                reopened.assets().get(Asset::Canvas),
                Some(moved.encode().as_str())
            );
            for role in [
                Asset::Model,
                Asset::Workspace,
                Asset::View,
                Asset::Reference,
                Asset::Evidence,
            ] {
                same_asset(&p, &reopened, role);
            }
            let run = reopened.run().unwrap();
            assert_eq!(run.independent.status, ReferenceStatus::Pass);
            assert_eq!(run.waves.channels()[0].values, [6.0; 4]);
        }
    }
}

#[test]
fn changed_canonical_source_requires_opt_in_even_when_waveform_is_unchanged() {
    let original = canvas();
    let p = project(Some(&original.encode()), true);
    let rename = apply(Edit::RenameNode {
        id: NodeId(2),
        name: "gain_renamed".into(),
    });
    let changed_amplitude = gain("4");
    let same_literal_value = gain("3.0");
    let raw = p.encode();
    for (draft, expected) in [
        (&changed_amplitude, 8.0),
        (&rename, 6.0),
        (&same_literal_value, 6.0),
    ] {
        patch_error(p.with_canvas(draft, false), "P_CANVAS_REFERENCE");
        let changed = p.with_canvas(draft, true).unwrap();
        let reopened = EngineeringProject::open(&changed.encode()).unwrap();
        assert_eq!(reopened.canvas_check(), CanvasCheck::Matched);
        assert_eq!(reopened.source(), draft.export_graph().unwrap());
        assert_eq!(reopened.assets().get(Asset::Reference), None);
        assert_eq!(reopened.assets().get(Asset::Evidence), None);
        same_asset(&p, &reopened, Asset::View);
        same_asset(&p, &reopened, Asset::Workspace);
        let r = reopened.run().unwrap();
        assert_eq!(r.exit(), 3);
        assert_eq!(r.waves.channels()[0].values, [expected; 4]);
    }
    assert_eq!(p.encode(), raw);
    assert_eq!(p.run().unwrap().exit(), 0);
}

#[test]
fn opaque_malformed_and_oversized_canvas_stay_opaque_to_opt_in_editor() {
    let original = canvas();
    let opaque: [&str; 4] = [
        "旧版视图，独立格式\r\n",
        "ruat-graph-document 9\nnext 1 1\n",
        "ruat-graph-document 1\nnext 1 1\nnode invalid\n",
        &"x".repeat(DOCUMENT_LIMIT + 1),
    ];
    for raw_canvas in opaque {
        let p = project(Some(raw_canvas), true);
        let raw = p.encode();
        assert!(matches!(p.canvas_check(), CanvasCheck::Opaque { .. }));
        for detach in [false, true] {
            patch_error(p.with_canvas(&original, detach), "P_CANVAS_OPAQUE");
        }
        let reopened = EngineeringProject::open(&raw).unwrap();
        assert_eq!(reopened.encode(), raw);
        assert_eq!(reopened.assets().get(Asset::Canvas), Some(raw_canvas));
        assert_eq!(p.run().unwrap().exit(), 0);
    }
}

#[test]
fn distinguish_invalid_graph_from_valid_divergent_model_and_never_adopt_either() {
    let wrong = apply(Edit::Connect {
        from: PortId::output(NodeId(2), 0),
        to: PortId::input(NodeId(3), 20),
    });
    let invalid = project(Some(&wrong.encode()), false);
    let CanvasCheck::InvalidGraph(problem) = invalid.canvas_check() else {
        panic!("expected a readable invalid graph")
    };
    assert_eq!(problem.port, Some(PortId::input(NodeId(3), 20)));

    let mismatched = project(Some(&gain("4").encode()), false);
    assert_eq!(mismatched.canvas_check(), CanvasCheck::Mismatch);
    for (bad, expected) in [
        (&invalid, "P_CANVAS_INVALID_GRAPH"),
        (&mismatched, "P_CANVAS_MISMATCH"),
    ] {
        let before = bad.encode();
        for detach in [false, true] {
            patch_error(bad.with_canvas(&canvas(), detach), expected);
        }
        assert_eq!(bad.encode(), before);
        assert_eq!(bad.run().unwrap().waves.channels()[0].values, [6.0; 4]);
    }
}

#[test]
fn empty_or_incomplete_draft_can_round_trip_but_cannot_become_project() {
    let mut editor = Editor::new(canvas());
    let first = editor.document().connections().next().unwrap().id;
    editor.apply(Edit::Disconnect { id: first }).unwrap();
    let incomplete = editor.into_document();
    let p = project(None, false);
    let before = p.encode();
    for draft in [GraphDocument::default(), incomplete] {
        let restored = GraphDocument::parse(&draft.encode()).unwrap();
        assert_eq!(restored, draft);
        assert!(EngineeringProject::from_canvas(&restored).is_err());
        assert!(p.with_canvas(&restored, true).is_err());
    }
    assert_eq!(p.encode(), before);
}

#[test]
fn new_canvas_builds_a_strict_archive_without_reference_or_second_input() {
    let edited = gain("4");
    let p = EngineeringProject::from_canvas(&edited).unwrap();
    let reopened = EngineeringProject::open(&p.encode()).unwrap();
    assert_eq!(reopened.canvas_check(), CanvasCheck::Matched);
    assert_eq!(reopened.assets().iter().count(), 2);
    assert_eq!(
        reopened.assets().get(Asset::Canvas),
        Some(edited.encode().as_str())
    );
    assert_eq!(reopened.source(), edited.export_graph().unwrap());
    let strict = ruat::graph::Graph::parse(reopened.source())
        .unwrap()
        .run()
        .unwrap();
    let combined = reopened.run().unwrap();
    assert_eq!(combined.exit(), 3);
    assert_eq!(strict.waves.csv(), combined.waves.csv());
    assert_eq!(combined.waves.channels()[0].values, [8.0; 4]);
}

#[test]
fn an_equation_project_is_not_replaceable_by_a_canvas() {
    let equation = "ruat 1\nstep 1e-5 10\nuse Vin V5\nuse R R1k\nuse C C1u\nstate Vc 0 V\nlet I = (Vin - Vc) / R\nrate Vc = I / C\ntrace Vc V\n";
    let catalog = "id\tvalue\tunit\tsource\nV5\t5\tV\tfixture\nR1k\t1000\tohm\tfixture\nC1u\t1e-6\tF\tfixture\n";
    let mut assets = SourceAssets::new(equation.into()).unwrap();
    assets.insert(Asset::Catalog, catalog.into()).unwrap();
    assets.insert(Asset::Canvas, canvas().encode()).unwrap();
    let p = EngineeringProject::compile(assets).unwrap();
    assert_eq!(p.canvas_check(), CanvasCheck::Mismatch);
    patch_error(p.with_canvas(&canvas(), true), "P_CANVAS_MODEL");
    assert_eq!(p.source(), equation);
}
