use ruat::{
    graph::Graph,
    graph_document::{
        DraftTarget, Edit, EditOutcome, Editor, GraphDocument, NodeId, PortId, Position,
    },
};

const PID: &str = include_str!("v05_session_pid.graph");

fn pid() -> GraphDocument {
    GraphDocument::import_graph(PID).unwrap()
}
fn id(doc: &GraphDocument, name: &str) -> NodeId {
    doc.nodes().find(|n| n.name == name).unwrap().id
}

#[test]
fn editable_and_strict_pid_round_trip_match_independent_response() {
    let doc = pid();
    let reopened = GraphDocument::parse(&doc.encode()).unwrap();
    assert_eq!(reopened, doc);
    assert_eq!(reopened.connections().count(), 5);
    assert!(
        reopened
            .connections()
            .any(|w| w.from.node == id(&reopened, "plant")
                && w.to == PortId::input(id(&reopened, "error"), 1))
    );

    let original = Graph::parse(PID).unwrap().run().unwrap();
    let exported = Graph::parse(&reopened.export_graph().unwrap())
        .unwrap()
        .run()
        .unwrap();
    assert_eq!(original.json(), exported.json());
    let trace = exported.waves.signal("output").unwrap();
    let mut max_abs = 0.0_f64;
    for (&t, &actual) in trace.time().iter().zip(trace.values()) {
        let u = (t - 0.2).max(0.);
        let expected = 1. - (-3. * u).exp() / 3. - 2. * (-6. * u).exp() / 3.;
        max_abs = max_abs.max((actual - expected).abs());
    }
    // Fixed RK4 evaluates the right-hand value at the step boundary.
    assert!(max_abs <= 1.0e-4, "max_abs={max_abs:.17e}");
}

#[test]
fn wrong_port_can_be_saved_then_undone_without_reusing_identity() {
    let mut editor = Editor::new(pid());
    let plant = id(editor.document(), "plant");
    let error = id(editor.document(), "error");
    let wrong = Edit::Connect {
        from: PortId::output(plant, 0),
        to: PortId::input(error, 20),
    };
    let EditOutcome::Connection(bad_id) = editor.apply(wrong).unwrap() else {
        panic!("expected wire")
    };
    let draft = GraphDocument::parse(&editor.document().encode()).unwrap();
    let problem = draft.compile().unwrap_err();
    assert_eq!(problem.target, Some(DraftTarget::Connection(bad_id)));
    assert!(problem.diagnostic.detail.contains("G_PORT"));
    assert_eq!(problem.port, Some(PortId::input(error, 20)));
    assert_eq!(problem.related_wires, vec![bad_id]);
    assert!(draft.export_graph().is_err());

    assert!(editor.undo());
    assert!(editor.document().compile().is_ok());
    assert!(editor.redo());
    assert_eq!(
        editor.document().compile().unwrap_err().target,
        Some(DraftTarget::Connection(bad_id))
    );
    assert!(editor.undo());

    let EditOutcome::Connection(new_id) = editor
        .apply(Edit::Connect {
            from: PortId::output(plant, 0),
            to: PortId::input(error, 1),
        })
        .unwrap()
    else {
        panic!("expected wire")
    };
    assert_ne!(new_id, bad_id);
    assert!(!editor.can_redo());
    assert!(
        editor
            .document()
            .compile()
            .unwrap_err()
            .diagnostic
            .detail
            .contains("G_DRIVER")
    );
}

#[test]
fn move_and_rename_do_not_change_links_delete_and_undo_restore_them() {
    let mut editor = Editor::new(pid());
    let plant = id(editor.document(), "plant");
    let original = editor.document().compile().unwrap().run().unwrap().json();
    let pos = Position { x: -23, y: 61 }.snap(16).unwrap();
    assert_eq!(pos, Position { x: -16, y: 64 });
    editor
        .apply(Edit::MoveNode {
            id: plant,
            position: pos,
        })
        .unwrap();
    assert!(editor.undo());
    assert_ne!(editor.document().node(plant).unwrap().position, pos);
    assert!(editor.redo());
    editor
        .apply(Edit::RenameNode {
            id: plant,
            name: "renamed".into(),
        })
        .unwrap();

    let reopened = GraphDocument::parse(&editor.document().encode()).unwrap();
    assert_eq!(reopened.node(plant).unwrap().position, pos);
    assert_eq!(id(&reopened, "renamed"), plant);
    assert!(
        reopened
            .export_graph()
            .unwrap()
            .contains("wire renamed.0 error.1")
    );
    assert_eq!(reopened.compile().unwrap().run().unwrap().json(), original);

    editor.apply(Edit::RemoveNode { id: plant }).unwrap();
    assert!(editor.document().node(plant).is_none());
    assert_eq!(editor.document().connections().count(), 2);
    assert!(editor.document().compile().is_err());
    assert!(editor.undo());
    assert_eq!(editor.document(), &reopened);
}

#[test]
fn invalid_structural_edits_are_atomic_and_versions_are_separate() {
    let doc = pid();
    let mut editor = Editor::new(doc.clone());
    let p = id(&doc, "plant");
    assert!(
        editor
            .apply(Edit::Connect {
                from: PortId::input(p, 0),
                to: PortId::output(p, 0)
            })
            .is_err()
    );
    assert!(
        editor
            .apply(Edit::RenameNode {
                id: p,
                name: "target".into()
            })
            .is_err()
    );
    assert_eq!(editor.document(), &doc);
    assert!(!editor.can_undo());
    assert!(GraphDocument::parse(PID).is_err());
    assert!(Graph::parse(&doc.encode()).is_err());
    assert!(GraphDocument::parse(&doc.encode().replace("document 1", "document 2")).is_err());
    assert!(GraphDocument::parse(&doc.encode().replace("next 6 6", "next 1 6")).is_err());
}

#[test]
fn examples_keep_events_and_compiler_errors_keep_stable_targets() {
    let src = "ruat-graph 1\ntime 0.01 1\nblock v constant V/s 1\nblock x integrator V 0\nblock y scope V\nwire v x\nwire x y\nevent hit x rising 0.25 0\n";
    let mut editor = Editor::new(GraphDocument::import_graph(src).unwrap());
    let x = id(editor.document(), "x");
    editor
        .apply(Edit::RenameNode {
            id: x,
            name: "changed".into(),
        })
        .unwrap();
    assert!(
        editor
            .document()
            .export_graph()
            .unwrap()
            .contains("event hit changed rising 0.25 0")
    );
    editor
        .apply(Edit::ConfigureNode {
            id: x,
            unit: "A".into(),
            args: vec!["0".into()],
        })
        .unwrap();
    let diagnostic = editor.document().compile().unwrap_err();
    assert!(matches!(
        diagnostic.target,
        Some(DraftTarget::Connection(_))
    ));
    assert_eq!(diagnostic.diagnostic.code, "E_UNIT_TYPE");
}

#[test]
fn missing_endpoint_and_algebraic_loop_resolve_to_stable_ids() {
    let base = "ruat-graph 1\ntime 0.01 1\nblock source constant V 1\nblock a gain V 1 1\nblock b gain V 1 1\nblock y scope V\nwire source a\nwire a b\nwire b y\n";
    let mut editor = Editor::new(GraphDocument::import_graph(base).unwrap());
    let a = id(editor.document(), "a");
    let b = id(editor.document(), "b");
    let discarded = editor
        .document()
        .connections()
        .find(|w| w.to.node == a)
        .unwrap()
        .id;
    let internal = editor
        .document()
        .connections()
        .find(|w| w.to.node == b)
        .unwrap()
        .id;
    editor.apply(Edit::Disconnect { id: discarded }).unwrap();
    let missing = editor.document().compile().unwrap_err();
    assert_eq!(missing.target, Some(DraftTarget::Node(a)));
    assert_eq!(missing.port, Some(PortId::input(a, 0)));
    assert!(missing.related_wires.is_empty());

    let EditOutcome::Connection(feedback) = editor
        .apply(Edit::Connect {
            from: PortId::output(b, 0),
            to: PortId::input(a, 0),
        })
        .unwrap()
    else {
        panic!("expected feedback wire")
    };
    let problem = editor.document().compile().unwrap_err();
    assert!(
        problem
            .diagnostic
            .detail
            .starts_with("G_LOOP algebraic loop:")
    );
    assert_eq!(problem.related_wires.len(), 2);
    assert!(problem.related_wires.contains(&internal));
    assert!(problem.related_wires.contains(&feedback));
    assert!(matches!(problem.target, Some(DraftTarget::Connection(_))));
}
