use ruat::{
    graph::{Graph, Kind, Port},
    graph_document::{
        ConnectionId, GraphDocument, NodeId, PortId, Position,
        subsystem::{
            Alias, BoundaryWire, Definition, DefinitionId, Endpoint, InstanceId, NodeOrigin,
            SubsystemDraft,
            codec::{CanvasV2, DocumentGuid, ENCODED_LIMIT, MAGIC},
        },
    },
};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::{Read as _, Write as _},
    process::{Command, Stdio},
};

const PID: &str = include_str!("v05_session_pid.graph");
const DEF: DefinitionId = DefinitionId(7);
const A: InstanceId = InstanceId(2);
const B: InstanceId = InstanceId(19);
const ID: DocumentGuid = DocumentGuid([
    0x5d, 0x96, 0xe1, 0x8f, 0x64, 0x18, 0x4e, 0x00, 0x95, 0x8a, 0xec, 0x83, 0x6f, 0xa3, 0xb3, 0x72,
]);
const GUID: &str = "5d96e18f-6418-4e00-958a-ec836fa3b372";

fn primitive(body: &str) -> GraphDocument {
    GraphDocument::parse(&format!("ruat-graph-document 1\nnext 1100 4500\n{body}")).unwrap()
}
fn voltage(unit: &str) -> Port {
    Port::real(unit).unwrap()
}
fn inlet(node: u32, index: u16, port_type: Port) -> Alias {
    Alias {
        local: PortId::input(NodeId(node), index),
        port_type,
    }
}
fn outlet(node: u32, index: u16, port_type: Port) -> Alias {
    Alias {
        local: PortId::output(NodeId(node), index),
        port_type,
    }
}
fn r_out(node: u32) -> Endpoint {
    Endpoint::Root(PortId::output(NodeId(node), 0))
}
fn r_in(node: u32, index: u16) -> Endpoint {
    Endpoint::Root(PortId::input(NodeId(node), index))
}
fn at(instance: InstanceId, port: u16) -> Endpoint {
    Endpoint::Instance { instance, port }
}
fn wire(id: u32, from: Endpoint, to: Endpoint) -> (ConnectionId, BoundaryWire) {
    (ConnectionId(id), BoundaryWire { from, to })
}
fn canvas(draft: SubsystemDraft) -> CanvasV2 {
    let instance_positions = draft
        .instances
        .keys()
        .map(|&id| {
            (
                id,
                if id == A {
                    Position {
                        x: -1000000,
                        y: 999999,
                    }
                } else {
                    Position { x: 17, y: -61 }
                },
            )
        })
        .collect();
    CanvasV2 {
        guid: ID,
        draft,
        instance_positions,
    }
}
fn stateful() -> CanvasV2 {
    canvas(SubsystemDraft {
        root: primitive(
            "time 0.125 1\nsolver rk4\n\
             node 1 1000000 -1000000 command_a step V/s 0.125 0 1\n\
             node 2 -8 50 command_b step V/s 0.375 0 -2\n\
             node 3 0 0 voltage_a scope V\n\
             node 4 5 9 voltage_b scope V\n",
        ),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: primitive(
                    "node 47 1 -6 sampled hold V/s 0.25\n\
                 node 88 0 224 accumulated integrator V 0\n\
                 node 99 -220 55 trace scope V\n\
                 connection 1 47 0 88 0\n\
                 connection 2 88 0 99 0\n",
                ),
                inputs: BTreeMap::from([(70, inlet(47, 0, voltage("V/s")))]),
                outputs: BTreeMap::from([(3, outlet(88, 0, voltage("V")))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF), (B, DEF)]),
        boundary: BTreeMap::from([
            wire(1, r_out(1), at(A, 70)),
            wire(2, r_out(2), at(B, 70)),
            wire(3, at(A, 3), r_in(3, 0)),
            wire(4, at(B, 3), r_in(4, 0)),
        ]),
    })
}
fn pid() -> CanvasV2 {
    canvas(SubsystemDraft {
        root: primitive(
            "time 0.0001 1.5\nsolver rk4\n\
             node 3 0 0 target step V 0.2 0 1\n\
             node 8 88 -48 error sum V +-\n\
             node 21 0 0 output scope V\n\
             connection 2 3 0 8 0\n",
        ),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: primitive(
                    "node 17 8 -5 controller pid V V 4.625 4.5 0.09375 0.25 -100 100\n\
                 node 31 32 0 plant transfer V V 1 1,1\n\
                 connection 4 17 0 31 0\n",
                ),
                inputs: BTreeMap::from([(7, inlet(17, 0, voltage("V")))]),
                outputs: BTreeMap::from([(48, outlet(31, 0, voltage("V")))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF)]),
        boundary: BTreeMap::from([
            wire(50, at(A, 48), r_in(8, 1)),
            wire(3, r_out(8), at(A, 7)),
            wire(22, at(A, 48), r_in(21, 0)),
        ]),
    })
}
fn bits(x: &[f64], y: &[f64]) {
    assert_eq!(x.len(), y.len());
    for (i, (&a, &b)) in x.iter().zip(y).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "index {i}");
    }
}
fn reject(bytes: &[u8], message: &str) {
    let issue = CanvasV2::decode(bytes).unwrap_err();
    assert!(issue.contains(message), "{issue:?} expected {message}");
}
fn altered(original: &str, from: &str, to: &str, message: &str) {
    assert!(original.contains(from), "missing fixture text {from:?}");
    reject(original.replacen(from, to, 1).as_bytes(), message);
}

#[test]
fn strict_v2_preserves_layout_guid_and_typed_structure_without_an_editable_flat_mirror() {
    let authored = stateful();
    let before = authored.draft.flatten().unwrap();
    let bytes = authored.encode().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(text.starts_with(&format!("{MAGIC}\ncanvas {GUID}\ncounts 1 2 4\n")));
    assert!(text.contains("instance 2 7 -1000000 999999\n"));
    assert!(text.contains("in 70 47 0 ordinary 1 1 2 -4 -1 0 0 0\n"));
    assert!(text.contains("wire 1 r 1 0 i 2 70\n"));
    assert!(text.contains("wire 3 i 2 3 r 3 0\n"));
    for forbidden in [
        "rh_",
        "ruat-graph 1",
        "runtime ",
        "samples ",
        "path ",
        "undo ",
    ] {
        assert!(!text.contains(forbidden), "{forbidden}");
    }
    let reopened = CanvasV2::decode(&bytes).unwrap();
    assert_eq!(reopened, authored);
    assert_eq!(reopened.encode().unwrap(), bytes);
    let after = reopened.draft.flatten().unwrap();
    assert_eq!(after.source, before.source);
    assert_eq!(after.node_names, before.node_names);
    assert_eq!(after.wire_origins, before.wire_origins);
    assert_eq!(
        reopened.draft.root.node(NodeId(1)).unwrap().position.x,
        1000000
    );
    assert_eq!(
        reopened.draft.definitions[&DEF]
            .document
            .node(NodeId(99))
            .unwrap()
            .position
            .y,
        55
    );

    let mut moved = reopened;
    moved.instance_positions.get_mut(&A).unwrap().y = -4;
    assert_ne!(moved.encode().unwrap(), bytes);
    assert_eq!(moved.draft.flatten().unwrap().source, before.source);
    assert_eq!(moved.draft.flatten().unwrap().node_names, before.node_names);
    assert!(
        GraphDocument::parse(text)
            .unwrap_err()
            .contains("D_VERSION")
    );
    reject(authored.draft.root.encode().as_bytes(), "H2_VERSION");
}

#[test]
fn reopened_pid_matches_original_uint64_bits_and_independent_step_on_15001_rows() {
    let bytes = pid().encode().unwrap();
    let reopened = CanvasV2::decode(&bytes).unwrap();
    let reference = Graph::parse(PID).unwrap().run().unwrap();
    let actual = reopened.draft.flatten().unwrap().graph.run().unwrap();
    let a = actual.waves.signal("output").unwrap();
    let b = reference.waves.signal("output").unwrap();
    assert_eq!(a.time().len(), 15_001);
    assert_eq!(a.unit(), b.unit());
    bits(a.time(), b.time());
    bits(a.values(), b.values());
    assert_eq!(
        (actual.accepted, actual.rejected),
        (reference.accepted, reference.rejected)
    );
    for (&t, &v) in a.time().iter().zip(a.values()) {
        let u = (t - 0.2).max(0.);
        let expected = 1. - (-3. * u).exp() / 3. - 2. * (-6. * u).exp() / 3.;
        assert!((v - expected).abs() <= 1e-4, "t={t} v={v}");
    }
}

fn to_hex(bytes: &[u8], dest: &mut String) {
    for &b in bytes {
        write!(dest, "{b:02x}").unwrap();
    }
}

fn signed_report(canvas: &CanvasV2) -> String {
    let mut report = String::new();
    let flattened = canvas.draft.flatten().unwrap();
    to_hex(&canvas.encode().unwrap(), &mut report);
    report.push('|');
    to_hex(flattened.source.as_bytes(), &mut report);
    let names = [A, B].map(|id| flattened.node_names[&NodeOrigin::Local(id, NodeId(99))].clone());
    let hold = [A, B].map(|id| flattened.node_names[&NodeOrigin::Local(id, NodeId(47))].clone());
    assert_ne!(names[0], names[1]);
    assert_ne!(hold[0], hold[1]);
    let run = flattened.graph.run().unwrap();
    let expected_time: Vec<_> = (0..=8).map(|i| f64::from(i) * 0.125).collect();
    bits(run.waves.time(), &expected_time);
    for (i, &root) in ["voltage_a", "voltage_b"].iter().enumerate() {
        let signal = run.waves.signal(&names[i]).unwrap();
        let exposed = run.waves.signal(root).unwrap();
        bits(signal.time(), &expected_time);
        bits(exposed.values(), signal.values());
        bits(&run.ticks[&hold[i]], &[0., 0.25, 0.5, 0.75, 1.]);
        write!(&mut report, "|{}|{}", names[i], hold[i]).unwrap();
        for (&x, &y) in signal.time().iter().zip(signal.values()) {
            let expected = if i == 0 {
                (x - 0.25).max(0.)
            } else {
                -2. * (x - 0.5).max(0.)
            };
            assert!((y - expected).abs() <= 2e-14, "i={i} x={x} y={y}");
            write!(&mut report, "/{:016x}:{:016x}", x.to_bits(), y.to_bits()).unwrap();
        }
    }
    report
}

#[test]
#[ignore = "invoked twice as a fresh stdin-only process by the round-trip test"]
fn codec_worker_reads_newer_buffer() {
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(ENCODED_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .unwrap();
    let canvas = CanvasV2::decode(&bytes).unwrap();
    println!("H2_CHILD_REPORT={}", signed_report(&canvas));
}

fn fresh_read(bytes: &[u8]) -> String {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "codec_worker_reads_newer_buffer",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stdout {}\nstderr {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut reports = stdout
        .lines()
        .filter_map(|s| s.split_once("H2_CHILD_REPORT=").map(|(_, v)| v));
    let report = reports.next().unwrap().to_string();
    assert!(reports.next().is_none());
    report
}

#[test]
fn two_fresh_processes_reopen_same_newer_buffer_and_own_separate_signed_state() {
    let authored = stateful();
    let bytes = authored.encode().unwrap();
    // The ABI is just memory->stdin in this prototype, never a product .ruaw.
    // Each child independently reads bytes, checks canonical v2 and runs Rust.
    let a = fresh_read(&bytes);
    let b = fresh_read(&bytes);
    assert_eq!(a, b);
    assert_eq!(a, signed_report(&authored));
}

#[test]
fn vectors_boolean_and_multibyte_units_keep_compiler_port_identity() {
    let resistance = voltage("Ω");
    let mut packed = resistance;
    packed.width = 2;
    let vector = canvas(SubsystemDraft {
        root: primitive(
            "time 0.125 0.125\nsolver discrete\n\
             node 1 0 0 input_a constant Ω 3\n\
             node 2 0 0 input_b constant Ω 7\n\
             node 3 0 0 open demux Ω 2\n\
             node 4 0 0 left scope Ω\n\
             node 5 0 0 right scope Ω\n\
             connection 1 3 0 4 0\nconnection 2 3 1 5 0\n",
        ),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: primitive("node 17 0 0 pack mux Ω 2\n"),
                inputs: BTreeMap::from([
                    (0, inlet(17, 0, resistance)),
                    (4, inlet(17, 1, resistance)),
                ]),
                outputs: BTreeMap::from([(0, outlet(17, 0, packed))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF)]),
        boundary: BTreeMap::from([
            wire(1, r_out(1), at(A, 0)),
            wire(2, r_out(2), at(A, 4)),
            wire(3, at(A, 0), r_in(3, 0)),
        ]),
    });
    let encoded = vector.encode().unwrap();
    let text = std::str::from_utf8(&encoded).unwrap();
    let fragment = vector.draft.definitions[&DEF].document.encode();
    assert!(fragment.len() > fragment.chars().count());
    let header = format!("definition 7 {} 2 1", fragment.len());
    assert!(text.contains(&header));
    assert!(text.contains("out 0 17 0 ordinary 2 "));
    altered(
        text,
        &header,
        &format!("definition 7 {} 2 1", fragment.chars().count()),
        "H2_CANONICAL",
    );
    let back = CanvasV2::decode(&encoded).unwrap();
    assert_eq!(back.draft.definitions[&DEF].outputs[&0].port_type, packed);
    let run = back.draft.flatten().unwrap().graph.run().unwrap();
    let a = run.waves.signal("left").unwrap();
    let b = run.waves.signal("right").unwrap();
    assert_eq!((a.unit(), b.unit()), ("Ω", "Ω"));
    bits(a.values(), &[3., 3.]);
    bits(b.values(), &[7., 7.]);

    let logic = Port {
        kind: Kind::Boolean,
        ..voltage("1")
    };
    let logical = canvas(SubsystemDraft {
        root: primitive(
            "time 0.125 0.125\nsolver discrete\n\
             node 1 0 0 lhs constant V 9\n\
             node 2 0 0 rhs constant V 2\n\
             node 3 0 0 greater compare 1 V gt\n\
             node 4 0 0 branch switch V\n\
             node 5 0 0 chosen scope V\n\
             connection 1 1 0 3 0\nconnection 2 2 0 3 1\n\
             connection 3 1 0 4 1\nconnection 4 2 0 4 2\nconnection 5 4 0 5 0\n",
        ),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: primitive("node 17 0 0 invert not 1\n"),
                inputs: BTreeMap::from([(1, inlet(17, 0, logic))]),
                outputs: BTreeMap::from([(1, outlet(17, 0, logic))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF)]),
        boundary: BTreeMap::from([wire(1, r_out(3), at(A, 1)), wire(2, at(A, 1), r_in(4, 0))]),
    });
    let encoded = logical.encode().unwrap();
    let text = std::str::from_utf8(&encoded).unwrap();
    assert!(text.contains("out 1 17 0 boolean 1 0 0 0 0 0 0 0\n"));
    altered(
        text,
        "boolean 1 0 0 0 0 0 0 0",
        "ordinary 1 0 0 0 0 0 0 0",
        "H2_TYPE",
    );
    let back = CanvasV2::decode(&encoded).unwrap();
    let run = back.draft.flatten().unwrap().graph.run().unwrap();
    bits(run.waves.signal("chosen").unwrap().values(), &[2., 2.]);
}

#[test]
fn malformed_versions_utf8_frames_counts_and_identities_are_not_interpreted() {
    let bytes = stateful().encode().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    let mut bad = bytes.clone();
    bad[1] = 0xff;
    reject(&bad, "H2_UTF8");
    reject(&vec![b'x'; ENCODED_LIMIT + 1], "H2_LIMIT");
    // Every incomplete byte prefix, not just a lucky boundary, must fail.
    for i in 0..bytes.len() {
        assert!(CanvasV2::decode(&bytes[..i]).is_err(), "prefix {i}");
    }
    altered(text, MAGIC, "ruat-graph-document 3", "H2_VERSION");
    altered(
        text,
        GUID,
        "00000000-0000-0000-0000-000000000000",
        "H2_GUID",
    );
    altered(
        text,
        GUID,
        "5D96E18F-6418-4E00-958A-EC836FA3B372",
        "H2_GUID",
    );
    altered(text, "counts 1 2 4", "counts 33 2 4", "H2_LIMIT");
    altered(text, "counts 1 2 4", "counts 1 65 4", "H2_LIMIT");
    altered(text, "counts 1 2 4", "counts 1 2 4097", "H2_LIMIT");
    altered(text, "counts 1 2 4", "counts 1 2 3", "H2_RECORD");
    altered(text, "root ", "root 999999999", "H2_LIMIT");
    altered(text, "root ", "unknown ", "H2_RECORD");
    altered(text, "instance 2 7", "instance 02 7", "H2_INTEGER");
    altered(text, "instance 2 7", "instance 0 7", "H2_ID");
    altered(text, "instance 2 7", "instance -2 7", "H2_INTEGER");
    altered(text, " -1000000 999999", " -1000001 999999", "H2_LAYOUT");
    reject(format!("{text}\n").as_bytes(), "H2_RECORD");
    reject(format!("{text}path material\n").as_bytes(), "H2_RECORD");
    reject(
        format!("{MAGIC}\n{}\n", "a".repeat(193)).as_bytes(),
        "H2_LIMIT",
    );
}

#[test]
fn duplicate_noncanonical_and_adversarial_owner_or_type_records_fail_closed() {
    let bytes = stateful().encode().unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    let begin = text.find("definition ").unwrap();
    let end = text.find("instance ").unwrap();
    let mut duplicate = text.to_string();
    duplicate.insert_str(end, &text[begin..end]);
    altered(
        &duplicate,
        "counts 1 2 4",
        "counts 2 2 4",
        "H2_ID duplicate definition",
    );
    altered(
        text,
        "instance 19 7",
        "instance 2 7",
        "H2_ID duplicate instance",
    );
    altered(
        text,
        "wire 4 i",
        "wire 1 i",
        "H2_ID duplicate boundary wire",
    );
    let alias = "in 70 47 0 ordinary 1 1 2 -4 -1 0 0 0\n";
    let def = &stateful().draft.definitions[&DEF].document.encode();
    let two_input = text.replace(
        &format!("definition 7 {} 1 1", def.len()),
        &format!("definition 7 {} 2 1", def.len()),
    );
    altered(
        &two_input,
        alias,
        &format!("{alias}{alias}"),
        "H2_ID duplicate alias",
    );
    altered(text, "in 70 47 0", "out 70 47 0", "H2_ALIAS wrong border");
    altered(text, "in 70 47 0", "in 70 3 0", "H2_ALIAS local node");
    altered(text, "in 70 47 0", "in 70 47 9", "H2_ALIAS");
    altered(text, "ordinary 1 1 2 -4", "frequency 1 1 2 -4", "H2_TYPE");
    altered(text, "ordinary 1 1 2 -4", "ordinary 2 1 2 -4", "H2_TYPE");
    altered(text, "ordinary 1 1 2 -4", "ordinary 1 1 2 -3", "H2_TYPE");
    altered(
        text,
        "wire 1 r 1 0 i 2 70\n",
        "wire 1 d 1 0 i 2 70\n",
        "H2_OWNER",
    );
    altered(
        text,
        "wire 1 r 1 0 i 2 70\n",
        "wire 1 r 88 0 i 2 70\n",
        "H2_MODEL H_CUT",
    );
    altered(
        text,
        "wire 1 r 1 0 i 2 70\n",
        "wire 1 r 1 0 i 2 71\n",
        "H2_MODEL H_CUT",
    );
    altered(
        text,
        "wire 1 r 1 0 i 2 70\n",
        "wire 1 r 1 0 i 99 70\n",
        "H2_MODEL H_CUT",
    );
    altered(
        text,
        "instance 19 7",
        "instance 19 8",
        "H2_MODEL H_INSTANCE",
    );
    altered(
        text,
        "wire 1 r 1 0 i 2 70\nwire 2 r 2 0 i 19 70\n",
        "wire 2 r 2 0 i 19 70\nwire 1 r 1 0 i 2 70\n",
        "H2_CANONICAL",
    );
}

#[test]
fn owning_old_primitive_format_and_rejecting_invalid_v2_never_modifies_the_draft() {
    let authored = stateful();
    let before = authored.encode().unwrap();
    let text = std::str::from_utf8(&before).unwrap();
    let fragment = authored.draft.definitions[&DEF].document.encode();
    for extra in ["event 88 r rising 0.25 0\n", "time 0.1 1\n"] {
        let owned = GraphDocument::parse(&format!("{fragment}{extra}"))
            .unwrap()
            .encode();
        let hostile = text
            .replace(
                &format!("definition 7 {} 1 1\n", fragment.len()),
                &format!("definition 7 {} 1 1\n", owned.len()),
            )
            .replace(&fragment, &owned);
        let reason = if extra.starts_with("event") {
            "H2_MODEL definition 7: H_EVENT"
        } else {
            "H2_MODEL definition 7: H_CLOCK"
        };
        reject(hostile.as_bytes(), reason);
    }
    altered(text, "root ", "root 0", "H2_INTEGER");
    altered(
        text,
        "ruat-graph-document 1",
        "ruat-graph-document 2",
        "H2_PRIMITIVE",
    );
    let mut bad = authored.clone();
    bad.instance_positions.remove(&B);
    assert!(bad.encode().unwrap_err().contains("H2_LAYOUT"));
    bad = authored.clone();
    bad.draft.boundary.remove(&ConnectionId(1));
    assert!(bad.encode().unwrap_err().contains("H2_MODEL H_CUT"));
    assert_eq!(authored.encode().unwrap(), before);
}
