use ruat::graph_document::{
    ConnectionId, DOCUMENT_LIMIT, DraftTarget, Edit, Editor, GraphDocument, NodeId, PortId,
    Position,
};
use std::{collections::BTreeSet, fmt::Write as _};

const PID: &str = include_str!("v05_session_pid.graph");
const RESET: &str = "ruat-graph 1\ntime 0.025 0.9\nsolver rk4\
\nblock rate constant V/s 1\nblock x integrator V 0\nblock trace scope V\
\nwire rate x\nwire x trace\nevent reset x rising 0.25 0\n";

fn import(source: &str) -> Editor {
    Editor::new(GraphDocument::import_graph(source).unwrap())
}

fn node(doc: &GraphDocument, name: &str) -> NodeId {
    doc.nodes().find(|node| node.name == name).unwrap().id
}

fn wire_ids(doc: &GraphDocument) -> Vec<ConnectionId> {
    doc.connections().map(|wire| wire.id).collect()
}

fn archive_contents(doc: &GraphDocument) -> String {
    // Undo restores structure but never the old next-ID counters.
    doc.encode()
        .lines()
        .filter(|line| !line.starts_with("next "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn copies_only_induced_pid_wires_and_undo_keeps_original_trace() {
    let mut editor = import(PID);
    let original = editor.document().clone();
    let strict = original.export_graph().unwrap();
    let expected = original.compile().unwrap().run().unwrap().waves.csv();
    assert_eq!(expected.lines().count(), 15002);
    let error = node(&original, "error");
    let controller = node(&original, "controller");
    let receipt = editor
        .duplicate_subgraph(&[controller, error], 32, -48)
        .unwrap();
    let expected_internal = original
        .connections()
        .find(|wire| wire.from.node == error && wire.to.node == controller)
        .unwrap();
    assert_eq!(
        receipt.nodes.keys().copied().collect::<Vec<_>>(),
        [error, controller]
    );
    assert_eq!(
        receipt.connections.keys().copied().collect::<Vec<_>>(),
        [expected_internal.id]
    );
    assert_eq!(receipt.omitted_incoming, [ConnectionId(1), ConnectionId(5)]);
    assert_eq!(receipt.omitted_outgoing, [ConnectionId(3)]);
    assert!(receipt.events.is_empty());
    let edit = editor.document();
    assert_eq!(edit.nodes().count(), 7);
    assert_eq!(edit.connections().count(), 6);
    assert_eq!(edit.time(), original.time());
    assert_eq!(edit.solver(), original.solver());
    for (source, clone) in receipt.nodes {
        let old = original.node(source).unwrap();
        let new = edit.node(clone).unwrap();
        assert!(source < clone);
        assert_eq!(
            (new.kind.as_str(), &new.args, new.unit.as_str()),
            (old.kind.as_str(), &old.args, old.unit.as_str())
        );
        assert_eq!(
            new.position,
            Position {
                x: old.position.x + 32,
                y: old.position.y - 48
            }
        );
    }
    for parent in original.connections() {
        assert_eq!(
            edit.connections().find(|wire| wire.id == parent.id),
            Some(parent)
        );
    }
    let fresh_error = node(edit, "error_copy");
    let fresh_controller = node(edit, "controller_copy");
    let cloned_wire = receipt.connections[&expected_internal.id];
    let cloned = edit
        .connections()
        .find(|wire| wire.id == cloned_wire)
        .unwrap();
    assert_eq!(
        cloned.from,
        PortId::output(fresh_error, expected_internal.from.index)
    );
    assert_eq!(
        cloned.to,
        PortId::input(fresh_controller, expected_internal.to.index)
    );
    let problem = edit.compile().unwrap_err();
    assert!(problem.diagnostic.detail.contains("G_MISSING"));
    assert_eq!(problem.target, Some(DraftTarget::Node(fresh_error)));
    assert_eq!(problem.port, Some(PortId::input(fresh_error, 0)));
    let saved = edit.encode();
    assert!(saved.starts_with("ruat-graph-document 1\n"));
    assert_eq!(GraphDocument::parse(&saved).unwrap(), *edit);
    assert!(
        GraphDocument::parse(&saved)
            .unwrap()
            .export_graph()
            .is_err()
    );

    assert!(editor.undo());
    assert_eq!(
        archive_contents(editor.document()),
        archive_contents(&original)
    );
    assert!(!editor.can_undo()); // the whole duplicate was one edit
    assert_eq!(editor.document().export_graph().unwrap(), strict);
    assert_eq!(
        editor
            .document()
            .compile()
            .unwrap()
            .run()
            .unwrap()
            .waves
            .csv(),
        expected
    );
    assert!(editor.redo());
    assert_eq!(editor.document().encode(), saved);
    assert!(editor.undo());
    let again = editor
        .duplicate_subgraph(&[error, controller], 32, -48)
        .unwrap();
    assert!(again.nodes[&error] > fresh_error);
    assert!(again.connections[&expected_internal.id] > cloned_wire);
    assert!(!editor.can_redo());
}

#[test]
fn self_contained_copy_owns_its_state_ports_and_literal_events() {
    let mut editor = import(RESET);
    let doc = editor.document().clone();
    let rate = node(&doc, "rate");
    let integrator = node(&doc, "x");
    let scope = node(&doc, "trace");
    let receipt = editor
        .duplicate_subgraph(&[scope, rate, integrator], -64, 48)
        .unwrap();
    assert!(receipt.omitted_incoming.is_empty() && receipt.omitted_outgoing.is_empty());
    assert_eq!(
        receipt.events.get("reset").map(String::as_str),
        Some("reset_copy")
    );
    let duplicate = editor.document().encode();
    assert!(duplicate.contains(&format!(
        "event {} reset_copy rising 0.25 0\n",
        receipt.nodes[&integrator].0
    )));
    assert!(duplicate.contains(&format!("event {} reset rising 0.25 0\n", integrator.0)));
    assert_eq!(
        GraphDocument::parse(&duplicate).unwrap(),
        *editor.document()
    );
    editor
        .apply(Edit::ConfigureNode {
            id: receipt.nodes[&rate],
            unit: "V/s".into(),
            args: vec!["2".into()],
        })
        .unwrap();
    let run = editor.document().compile().unwrap().run().unwrap();
    let mut series = BTreeSet::new();
    for record in &run.events {
        series.insert(record.id.as_str());
    }
    assert_eq!(series, ["reset", "reset_copy"].into_iter().collect());
    for (name, slope, period, count) in [("reset", 1., 0.25, 3), ("reset_copy", 2., 0.125, 7)] {
        let events = run
            .events
            .iter()
            .filter(|event| event.id == name)
            .collect::<Vec<_>>();
        assert_eq!(events.len(), count, "{name}");
        for (index, event) in events.iter().enumerate() {
            let exact = (index + 1) as f64 * period;
            assert!(
                (event.time - exact).abs() < 1e-8,
                "{name}: {} vs {exact}",
                event.time
            );
            assert!((event.before - 0.25).abs() < 1e-8);
            assert_eq!(event.after, 0.);
        }
        let trace_name = if name == "reset" {
            "trace"
        } else {
            "trace_copy"
        };
        let trace = run
            .waves
            .channels()
            .iter()
            .find(|trace| trace.name == trace_name)
            .unwrap();
        let t = run.waves.time()[trace.values.len() - 1];
        assert!(
            (trace.values[trace.values.len() - 1] - slope * (t - period * count as f64)).abs()
                < 1e-8
        );
    }
}

#[test]
fn nonlocal_or_invalid_selected_event_rejects_without_touching_document() {
    let normal = import(RESET).document().encode();
    for bad in [
        "rising another.0 0",
        "rising 0.25 other_state",
        "either 0.25 0",
        "falling NaN 0",
        "rising 1 1",
    ] {
        let source = normal.replace("rising 0.25 0", bad);
        assert_ne!(source, normal);
        let mut editor = Editor::new(GraphDocument::parse(&source).unwrap());
        let target = node(editor.document(), "x");
        let unselected = node(editor.document(), "rate");
        assert!(
            editor
                .duplicate_subgraph(&[target], 32, 0)
                .unwrap_err()
                .starts_with("D_DUPLICATE_EVENT")
        );
        assert_eq!(editor.document().encode(), source);
        assert!(!editor.can_undo());
        let receipt = editor.duplicate_subgraph(&[unselected], 32, 0).unwrap();
        assert!(receipt.events.is_empty());
        assert!(editor.document().encode().contains(bad));
    }
}

#[test]
fn canvas_v1_duplicate_naming_and_edge_identity_preserve_bad_draft_ports() {
    let long = format!("a{}", "b".repeat(47));
    let occupied = format!("{}_copy", &long[..43]);
    let draft = format!(
        "ruat-graph-document 1\nnext 6 9\ntime 0.1 1\nnode 1 11 22 {long} constant V 4\
\nnode 2 12 40 {occupied} gain V 1\nnode 3 200 55 tap scope V\
\nconnection 4 1 20 2 13\nconnection 7 2 0 3 0\n"
    );
    let original = GraphDocument::parse(&draft).unwrap();
    let mut a = Editor::new(original.clone());
    let mut b = Editor::new(original.clone());
    let ids = [NodeId(1), NodeId(2)];
    let receipt = a.duplicate_subgraph(&ids, -5, 9).unwrap();
    assert_eq!(
        receipt,
        b.duplicate_subgraph(&[ids[1], ids[0]], -5, 9).unwrap()
    );
    assert_eq!(a.document().encode(), b.document().encode());
    assert_eq!(
        a.document().node(receipt.nodes[&ids[0]]).unwrap().name,
        format!("{}_copy2", &long[..42])
    );
    assert_eq!(
        a.document().node(receipt.nodes[&ids[1]]).unwrap().name,
        format!("{}_copy3", &long[..42])
    );
    assert_eq!(receipt.omitted_outgoing, [ConnectionId(7)]);
    assert!(receipt.omitted_incoming.is_empty());
    let duplicate = a
        .document()
        .connections()
        .find(|w| w.id == receipt.connections[&ConnectionId(4)])
        .unwrap();
    assert_eq!(duplicate.from, PortId::output(receipt.nodes[&ids[0]], 20));
    assert_eq!(duplicate.to, PortId::input(receipt.nodes[&ids[1]], 13));
    assert_eq!(
        wire_ids(a.document()),
        [ConnectionId(4), ConnectionId(7), ConnectionId(9)]
    );
    let reopened = GraphDocument::parse(&a.document().encode()).unwrap();
    assert_eq!(reopened, *a.document());
    assert!(reopened.compile().is_err());
}

#[test]
fn rejected_selection_coordinates_and_counter_exhaustion_restore_redo_without_consuming_ids() {
    let mut editor = import(PID);
    let id = node(editor.document(), "target");
    editor
        .apply(Edit::MoveNode {
            id,
            position: Position { x: 60, y: 80 },
        })
        .unwrap();
    assert!(editor.undo());
    let before = editor.document().encode();
    for (ids, dx, dy) in [
        (vec![], 32, 32),
        (vec![id, id], 32, 32),
        (vec![NodeId(0)], 32, 32),
        (vec![id, NodeId(99)], 32, 32),
        (vec![id], 1_000_001, 0),
        (vec![node(editor.document(), "error")], i32::MAX, 0),
    ] {
        assert!(editor.duplicate_subgraph(&ids, dx, dy).is_err());
        assert_eq!(editor.document().encode(), before);
        assert!(!editor.can_undo());
        assert!(editor.can_redo());
    }
    assert!(editor.redo());
    assert_eq!(
        editor.document().node(id).unwrap().position,
        Position { x: 60, y: 80 }
    );

    let base = import(PID).document().encode();
    for (input, needle) in [
        (
            base.replace("next 6 6\n", "next 4294967294 6\n"),
            "node IDs",
        ),
        (
            base.replace("next 6 6\n", "next 6 4294967295\n"),
            "connection IDs",
        ),
    ] {
        assert_ne!(input, base);
        let mut capped = Editor::new(GraphDocument::parse(&input).unwrap());
        assert!(
            capped
                .duplicate_subgraph(&[NodeId(1), NodeId(2)], 2, 3)
                .unwrap_err()
                .contains(needle)
        );
        assert_eq!(capped.document().encode(), input);
        assert!(!capped.can_undo() && !capped.can_redo());
    }
}

#[test]
fn no_partial_commit_at_node_wire_event_or_encoded_byte_bounds() {
    let mut nodes = String::from("ruat-graph-document 1\nnext 513 1\n");
    for id in 1..=512 {
        writeln!(nodes, "node {id} 0 0 n{id} constant V 1").unwrap();
    }
    let mut wires = String::from(
        "ruat-graph-document 1\nnext 3 4097\nnode 1 0 0 driver constant V 1\nnode 2 16 16 tap scope V\n",
    );
    for id in 1..=4096 {
        writeln!(wires, "connection {id} 1 0 2 0").unwrap();
    }
    let mut events = String::from("ruat-graph-document 1\nnext 2 1\nnode 1 0 0 x integrator V 0\n");
    for id in 1..=64 {
        writeln!(events, "event 1 e{id} rising 3 -2").unwrap();
    }
    let mut bytes = String::from("ruat-graph-document 1\nnext 101 1\n");
    let large_token = "x".repeat(3895);
    for id in 1..=100 {
        writeln!(bytes, "node {id} 0 0 n{id} constant V {large_token}").unwrap();
    }
    assert!(bytes.len() < DOCUMENT_LIMIT);
    assert!(bytes.len() + large_token.len() > DOCUMENT_LIMIT);
    for (source, ids, expected) in [
        (nodes, vec![NodeId(1)], "item limit"),
        (wires, vec![NodeId(1), NodeId(2)], "item limit"),
        (events, vec![NodeId(1)], "item limit"),
        (bytes, vec![NodeId(1)], "encoded document too large"),
    ] {
        let mut editor = Editor::new(GraphDocument::parse(&source).unwrap());
        let original = editor.document().encode();
        assert!(
            editor
                .duplicate_subgraph(&ids, 16, 16)
                .unwrap_err()
                .contains(expected)
        );
        assert_eq!(editor.document().encode(), original);
        assert!(!editor.can_undo() && !editor.can_redo());
    }
}

#[test]
fn compiled_vector_clone_preserves_nonzero_port_numbers_without_implicit_drivers() {
    let mut editor = import(
        "ruat-graph 1\ntime 0.25 0.5\nsolver discrete\
\nblock a constant V 5\nblock b constant V 8\nblock pack mux V 2\nblock split demux V 2\
\nblock first scope V\nblock second scope V\
\nwire a pack.0\nwire b pack.1\nwire pack split\nwire split.0 first\nwire split.1 second\n",
    );
    let origin = editor.document().clone();
    let selected = origin.nodes().map(|item| item.id).collect::<Vec<_>>();
    let receipt = editor.duplicate_subgraph(&selected, 64, 64).unwrap();
    assert_eq!(receipt.connections.len(), 5);
    assert!(receipt.omitted_incoming.is_empty() && receipt.omitted_outgoing.is_empty());
    for wire in origin.connections() {
        let id = receipt.connections[&wire.id];
        let cloned = editor
            .document()
            .connections()
            .find(|wire| wire.id == id)
            .unwrap();
        assert_eq!(
            cloned.from,
            PortId::output(receipt.nodes[&wire.from.node], wire.from.index)
        );
        assert_eq!(
            cloned.to,
            PortId::input(receipt.nodes[&wire.to.node], wire.to.index)
        );
    }
    let run = editor.document().compile().unwrap().run().unwrap();
    for (key, expected) in [
        ("first", 5.),
        ("first_copy", 5.),
        ("second", 8.),
        ("second_copy", 8.),
    ] {
        let channel = run
            .waves
            .channels()
            .iter()
            .find(|channel| channel.name == key)
            .unwrap();
        assert_eq!(channel.values, [expected; 3]);
    }
}
