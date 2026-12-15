use ruat::{
    graph::{Graph, GraphSession, Kind, Port, SessionStatus},
    graph_document::{
        ConnectionId, GraphDocument, NodeId, PortId,
        subsystem::{
            Alias, BoundaryWire, Definition, DefinitionId, Endpoint, InstanceId, NodeOrigin,
            SubsystemDraft, WireOrigin,
        },
    },
};
use std::{collections::BTreeMap, fmt::Write as _};

const PID: &str = include_str!("v05_session_pid.graph");
const DEF: DefinitionId = DefinitionId(7);
const A: InstanceId = InstanceId(2);
const B: InstanceId = InstanceId(19);

fn document(body: &str) -> GraphDocument {
    GraphDocument::parse(&format!("ruat-graph-document 1\nnext 1100 4500\n{body}")).unwrap()
}
fn inlet(id: u32, index: u16, symbol: &str) -> Alias {
    Alias {
        local: PortId::input(NodeId(id), index),
        port_type: Port::real(symbol).unwrap(),
    }
}
fn outlet(id: u32, index: u16, symbol: &str) -> Alias {
    Alias {
        local: PortId::output(NodeId(id), index),
        port_type: Port::real(symbol).unwrap(),
    }
}
fn at(instance: InstanceId, port: u16) -> Endpoint {
    Endpoint::Instance { instance, port }
}
fn from_root(id: u32) -> Endpoint {
    Endpoint::Root(PortId::output(NodeId(id), 0))
}
fn to_root(id: u32) -> Endpoint {
    Endpoint::Root(PortId::input(NodeId(id), 0))
}
fn cut(id: u32, from: Endpoint, to: Endpoint) -> (ConnectionId, BoundaryWire) {
    (ConnectionId(id), BoundaryWire { from, to })
}
fn reject(draft: &SubsystemDraft, reason: &str) {
    let frozen = draft.clone();
    let problem = draft.flatten().unwrap_err();
    assert!(problem.contains(reason), "{problem}");
    assert_eq!(*draft, frozen);
}
fn equal_bits(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len());
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        assert_eq!(x.to_bits(), y.to_bits(), "row {i}: {x:.17e} vs {y:.17e}");
    }
}

fn pid_subsystem() -> SubsystemDraft {
    // Independent authored PID fixture is pinned; here the controller and
    // plant are owned by a real reusable definition, not root-hidden nodes.
    SubsystemDraft {
        root: document(
            "time 0.0001 1.5\nsolver rk4\n\
             node 3 0 0 target step V 0.2 0 1\n\
             node 8 0 0 error sum V +-\n\
             node 21 0 0 output scope V\n\
             connection 2 3 0 8 0\n",
        ),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: document(
                    "node 17 0 0 controller pid V V 4.625 4.5 0.09375 0.25 -100 100\n\
                     node 31 0 0 plant transfer V V 1 1,1\n\
                     connection 4 17 0 31 0\n",
                ),
                inputs: BTreeMap::from([(7, inlet(17, 0, "V"))]),
                outputs: BTreeMap::from([(48, outlet(31, 0, "V"))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF)]),
        boundary: BTreeMap::from([
            cut(50, at(A, 48), Endpoint::Root(PortId::input(NodeId(8), 1))),
            cut(3, from_root(8), at(A, 7)),
            cut(22, at(A, 48), to_root(21)),
        ]),
    }
}

#[test]
fn typed_pid_cut_preserves_every_original_sample_and_independent_response() {
    let draft = pid_subsystem();
    let original = Graph::parse(PID).unwrap().run().unwrap();
    let result = draft.flatten().unwrap();
    assert_eq!(draft.root.nodes().count(), 3);
    assert_eq!(result.graph.blocks().count(), 5);
    assert_eq!(result.wire_origins.len(), 5);
    assert_eq!(
        result.wire_origins.values().copied().collect::<Vec<_>>(),
        [
            WireOrigin::Root(ConnectionId(2)),
            WireOrigin::Local(A, ConnectionId(4)),
            WireOrigin::Boundary(ConnectionId(3)),
            WireOrigin::Boundary(ConnectionId(22)),
            WireOrigin::Boundary(ConnectionId(50)),
        ]
    );
    let plant = &result.node_names[&NodeOrigin::Local(A, NodeId(31))];
    assert!(result.source.contains(&format!("wire {plant}.0 error.1\n")));
    let flat = result.graph.run().unwrap();
    assert_eq!(
        (flat.accepted, flat.rejected),
        (original.accepted, original.rejected)
    );
    assert_eq!(flat.solver, original.solver);
    assert_eq!(flat.ticks, original.ticks);
    assert!(flat.events.is_empty() && original.events.is_empty());
    assert_eq!(flat.waves.time().len(), 15_001);
    equal_bits(flat.waves.time(), original.waves.time());
    let measured = flat.waves.signal("output").unwrap();
    let baseline = original.waves.signal("output").unwrap();
    assert_eq!((measured.unit(), baseline.unit()), ("V", "V"));
    equal_bits(measured.values(), baseline.values());
    let max_abs = measured
        .time()
        .iter()
        .zip(measured.values())
        .map(|(&t, &y)| {
            let u = (t - 0.2).max(0.);
            (y - (1. - (-3. * u).exp() / 3. - 2. * (-6. * u).exp() / 3.)).abs()
        })
        .fold(0_f64, f64::max);
    assert!(max_abs <= 1.0e-4, "max_abs={max_abs:.17e}");

    // Ordinary flat v1 reopen is proven. This does not serialize hierarchies.
    let reopened = GraphDocument::import_graph(&result.source).unwrap();
    let rerun = reopened.compile().unwrap().run().unwrap();
    assert_eq!(rerun.waves.csv(), original.waves.csv());
}

#[test]
fn stable_mapping_survives_primitive_reopens_and_insertion_order() {
    let draft = pid_subsystem();
    let mut reordered = draft.clone();
    reordered.root = GraphDocument::parse(&draft.root.encode()).unwrap();
    let local = &mut reordered.definitions.get_mut(&DEF).unwrap().document;
    *local = GraphDocument::parse(&local.encode()).unwrap();
    let wires: Vec<_> = reordered
        .boundary
        .iter()
        .rev()
        .map(|(&k, &v)| (k, v))
        .collect();
    reordered.boundary = wires.into_iter().collect();
    let flat = draft.flatten().unwrap();
    let repeated = reordered.flatten().unwrap();
    assert_eq!(flat.source, repeated.source);
    assert_eq!(flat.node_names, repeated.node_names);
    assert_eq!(flat.wire_origins, repeated.wire_origins);
}

fn multirate_subsystem() -> SubsystemDraft {
    SubsystemDraft {
        root: document(
            "time 0.125 1\nsolver rk4\n\
             node 1 0 0 command_a step V/s 0.125 0 1\n\
             node 2 0 0 command_b step V/s 0.375 0 -2\n\
             node 3 0 0 voltage_a scope V\n\
             node 4 0 0 voltage_b scope V\n",
        ),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: document(
                    "node 47 0 0 sampled hold V/s 0.25\n\
                     node 88 0 0 accumulated integrator V 0\n\
                     node 99 0 0 trace scope V\n\
                     connection 1 47 0 88 0\n\
                     connection 2 88 0 99 0\n",
                ),
                inputs: BTreeMap::from([(70, inlet(47, 0, "V/s"))]),
                outputs: BTreeMap::from([(3, outlet(88, 0, "V"))]),
            },
        )]),
        instances: BTreeMap::from([(B, DEF), (A, DEF)]),
        boundary: BTreeMap::from([
            cut(1, from_root(1), at(A, 70)),
            cut(2, from_root(2), at(B, 70)),
            cut(3, at(A, 3), to_root(3)),
            cut(4, at(B, 3), to_root(4)),
        ]),
    }
}

#[test]
fn two_instances_own_signed_independent_state_hold_ticks_and_scope_identity() {
    let draft = multirate_subsystem();
    let flat = draft.flatten().unwrap();
    let t: Vec<_> = (0..=8).map(|i| f64::from(i) * 0.125).collect();
    let tick = [0., 0.25, 0.5, 0.75, 1.];
    let scopes = [A, B].map(|id| flat.node_names[&NodeOrigin::Local(id, NodeId(99))].clone());
    let holds = [A, B].map(|id| flat.node_names[&NodeOrigin::Local(id, NodeId(47))].clone());
    assert_ne!(scopes[0], scopes[1]);
    assert_ne!(holds[0], holds[1]);
    let mut session = GraphSession::new(flat.graph).unwrap();
    assert_eq!(session.status(), SessionStatus::Paused);
    assert_eq!(session.times().len(), 0);
    for (i, &stamp) in t.iter().enumerate() {
        let now = session.step().unwrap().unwrap();
        assert_eq!(now.time.to_bits(), stamp.to_bits());
        assert_eq!(now.index, i);
        assert_eq!(session.times().len(), i + 1);
    }
    assert_eq!(session.status(), SessionStatus::Finished);
    let output = session.into_run().unwrap();
    let ms = Graph::parse(&flat.source).unwrap().run().unwrap();
    assert_eq!(output.waves.csv(), ms.waves.csv());
    equal_bits(output.waves.time(), &t);
    assert_eq!(output.ticks.len(), 2);
    for name in holds {
        equal_bits(&output.ticks[&name], &tick);
    }
    for (i, names) in [
        ["voltage_a", scopes[0].as_str()],
        ["voltage_b", scopes[1].as_str()],
    ]
    .into_iter()
    .enumerate()
    {
        for name in names {
            let trace = output.waves.signal(name).unwrap();
            assert_eq!(trace.unit(), "V");
            for (&stamp, &y) in t.iter().zip(trace.values()) {
                let expected = if i == 0 {
                    (stamp - 0.25_f64).max(0.)
                } else {
                    -2. * (stamp - 0.5_f64).max(0.)
                };
                assert!((y - expected).abs() <= 2e-14, "{name}: t={stamp} y={y}");
            }
        }
    }
}

fn gain_subsystem(unit: &str, from_unit: &str) -> SubsystemDraft {
    SubsystemDraft {
        root: document(&format!(
            "time 0.125 0.125\nsolver discrete\n\
             node 1 0 0 command constant {from_unit} 1000\n\
             node 2 0 0 trace scope {unit}\n"
        )),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: document(&format!("node 17 0 0 amp gain {unit} 2\n")),
                inputs: BTreeMap::from([(11, inlet(17, 0, unit))]),
                outputs: BTreeMap::from([(11, outlet(17, 0, unit))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF), (B, DEF)]),
        boundary: BTreeMap::from([
            cut(60, from_root(1), at(A, 11)),
            cut(61, at(A, 11), at(B, 11)),
            cut(62, at(B, 11), to_root(2)),
        ]),
    }
}

#[test]
fn explicit_instance_to_instance_cut_keeps_existing_si_and_no_hidden_gain() {
    let result = gain_subsystem("V", "mV").flatten().unwrap();
    assert_eq!(result.graph.blocks().count(), 4);
    assert_eq!(result.wire_origins.len(), 3);
    let run = result.graph.run().unwrap();
    let trace = run.waves.signal("trace").unwrap();
    equal_bits(trace.values(), &[4., 4.]);
    assert_eq!(trace.unit(), "V");
}

#[test]
fn boundary_uses_real_compiler_kind_width_direction_and_node_arity() {
    reject(
        &gain_subsystem("rad/s", "Hz"),
        "H_GRAPH Boundary(ConnectionId(60))",
    );
    reject(&gain_subsystem("rad/s", "Hz"), "G_TYPE incompatible ports");

    let mut draft = gain_subsystem("V", "V");
    let original = draft.definitions[&DEF].inputs[&11];
    for port_type in [
        Port::real("A").unwrap(),
        Port {
            kind: Kind::Boolean,
            ..original.port_type
        },
        Port {
            width: 2,
            ..original.port_type
        },
    ] {
        draft.definitions.get_mut(&DEF).unwrap().inputs.insert(
            11,
            Alias {
                port_type,
                ..original
            },
        );
        reject(&draft, "H_TYPE");
    }
    let inputs = &mut draft.definitions.get_mut(&DEF).unwrap().inputs;
    inputs.insert(11, inlet(17, 5, "V"));
    reject(&draft, "H_BORDER invalid primitive port");
    draft
        .definitions
        .get_mut(&DEF)
        .unwrap()
        .inputs
        .insert(11, outlet(17, 0, "V"));
    reject(&draft, "H_BORDER wrong-side");
    draft.definitions.get_mut(&DEF).unwrap().inputs.clear();
    reject(&draft, "H_BORDER expected");
}

#[test]
fn incomplete_duplicate_implicit_and_wrong_owner_cuts_are_rejected_atomically() {
    let base = multirate_subsystem();
    let mut draft = base.clone();
    draft.boundary.remove(&ConnectionId(1));
    reject(&draft, "H_CUT instance 2 inlet 70 not driven");

    draft = base.clone();
    draft.boundary.extend([cut(9, from_root(2), at(A, 70))]);
    reject(&draft, "H_DRIVER instance 2 inlet 70");

    draft = base.clone();
    draft.boundary.extend([cut(9, from_root(1), to_root(3))]);
    reject(&draft, "H_CUT same-owner");

    draft = base.clone();
    draft.boundary.extend([cut(9, at(B, 3), at(B, 70))]);
    reject(&draft, "H_CUT same-owner");

    draft = base.clone();
    draft.boundary.extend([cut(9, from_root(88), to_root(3))]);
    reject(&draft, "H_CUT root endpoint");

    draft = base.clone();
    draft.boundary.extend([cut(9, at(A, 70), to_root(3))]);
    reject(&draft, "H_CUT unknown directional border port");

    draft = base.clone();
    draft
        .boundary
        .extend([cut(9, at(InstanceId(999), 3), to_root(3))]);
    reject(&draft, "H_CUT unknown instance");

    draft = base.clone();
    draft.instances.insert(A, DefinitionId(9));
    reject(&draft, "H_INSTANCE unknown definition");

    draft = base.clone();
    draft.boundary.extend([cut(0, at(A, 3), to_root(3))]);
    reject(&draft, "H_ID zero boundary");

    draft = base.clone();
    let input_type = inlet(88, 0, "V/s");
    draft
        .definitions
        .get_mut(&DEF)
        .unwrap()
        .inputs
        .insert(71, input_type);
    reject(&draft, "H_DRIVER inlet 71 also has an internal driver");

    draft = base;
    let definition = draft.definitions.get_mut(&DEF).unwrap();
    definition.inputs.insert(71, definition.inputs[&70]);
    reject(&draft, "H_BORDER wrong-side or repeated local alias");
}

#[test]
fn a_cross_instance_algebraic_loop_still_reaches_the_real_compiler() {
    let mut draft = gain_subsystem("V", "V");
    draft.boundary.extend([cut(60, at(B, 11), at(A, 11))]);
    reject(&draft, "G_LOOP algebraic loop");
}

#[test]
fn unsupported_events_clocks_nested_records_and_namespace_are_not_flattened() {
    let base = multirate_subsystem();
    let mut draft = base.clone();
    let template = base.definitions[&DEF].document.encode();
    for directive in ["time 0.25 1\n", "solver rk4\n"] {
        draft.definitions.get_mut(&DEF).unwrap().document =
            GraphDocument::parse(&format!("{template}{directive}")).unwrap();
        reject(&draft, "H_CLOCK");
    }
    draft.definitions.get_mut(&DEF).unwrap().document =
        GraphDocument::parse(&format!("{template}event 88 reset rising 0.2 0\n")).unwrap();
    reject(&draft, "H_EVENT definition");
    assert!(GraphDocument::parse(&format!("{template}instance 5 definition 7\n")).is_err());

    draft = base.clone();
    let root_text = base.root.encode();
    draft.root = GraphDocument::parse(&format!("{root_text}event 1 reset rising 0.2 0\n")).unwrap();
    reject(&draft, "H_EVENT events");

    draft = base;
    draft.root =
        GraphDocument::parse(&root_text.replace("command_b", "rh_00000002_00000058")).unwrap();
    reject(&draft, "H_ID reserved");
}

#[test]
fn expanded_node_wire_and_serialized_size_have_separate_hard_limits() {
    let mut draft = gain_subsystem("V", "V");
    let template = draft.definitions[&DEF].document.encode();
    let mut oversized_nodes = template.clone();
    for id in 100..111 {
        writeln!(&mut oversized_nodes, "node {id} 0 0 n{id} constant V 0").unwrap();
    }
    draft.definitions.get_mut(&DEF).unwrap().document =
        GraphDocument::parse(&oversized_nodes).unwrap();
    draft.instances = (1..=64).map(|i| (InstanceId(i), DEF)).collect();
    reject(&draft, "H_LIMIT expanded node or wire");

    let mut oversized_wires = template.clone();
    for id in 1..=65 {
        writeln!(&mut oversized_wires, "connection {id} 17 0 17 0").unwrap();
    }
    draft.definitions.get_mut(&DEF).unwrap().document =
        GraphDocument::parse(&oversized_wires).unwrap();
    reject(&draft, "H_LIMIT expanded node or wire");

    let mut byte_heavy = template;
    let digits = "0".repeat(3600);
    for id in 100..104 {
        writeln!(&mut byte_heavy, "node {id} 0 0 n{id} constant V {digits}").unwrap();
    }
    draft.definitions.get_mut(&DEF).unwrap().document = GraphDocument::parse(&byte_heavy).unwrap();
    draft.instances = (1..=20).map(|i| (InstanceId(i), DEF)).collect();
    draft.boundary = (1..=20)
        .map(|i| cut(i, from_root(1), at(InstanceId(i), 11)))
        .chain([cut(100, at(InstanceId(20), 11), to_root(2))])
        .collect();
    reject(&draft, "H_LIMIT expanded graph byte limit");
}
