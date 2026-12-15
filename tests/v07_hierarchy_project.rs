use ruat::{
    engineering_project::{Asset, EngineeringProject, SourceAssets},
    graph::Port,
    graph_document::{
        ConnectionId, GraphDocument, NodeId, PortId, Position,
        subsystem::{
            Alias, BoundaryWire, Definition, DefinitionId, Endpoint, InstanceId, NodeOrigin,
            SubsystemDraft,
            codec::{CanvasV2, DocumentGuid},
        },
    },
};
use std::{
    collections::BTreeMap,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

const PID: &str = include_str!("v05_session_pid.graph");
const DEF: DefinitionId = DefinitionId(7);
const A: InstanceId = InstanceId(2);
const B: InstanceId = InstanceId(19);
const GUID: DocumentGuid = DocumentGuid([5, 4, 2, 7, 0, 8, 8, 3, 2, 1, 3, 9, 0, 1, 1, 2]);
const WORKSPACE: &str = "ruat-workspace 1\r\nvar\tx\t1\t1\t2\r\n";
const VIEW: &str = "{\"note\":\"原始视图\"}\r\n";
const REFERENCE: &str = "time_s,output_V\n0,6\n0.25,6\n0.5,6\n0.75,6\n";
const EVIDENCE: &str = "ruat-reference 1\nsource Independent 2 V times gain 3\nrevision fixture-h-v2\nconditions Synthetic voltage\ntolerance output 1e-12 0\n";
const PREFIX: &str = "ruat-hierarchy-source 1 stored\n";
static NEXT: AtomicU64 = AtomicU64::new(0);

fn primitive(body: &str) -> GraphDocument {
    GraphDocument::parse(&format!("ruat-graph-document 1\nnext 1100 4500\n{body}")).unwrap()
}
fn rin(node: u32, index: u16) -> Endpoint {
    Endpoint::Root(PortId::input(NodeId(node), index))
}
fn rout(node: u32) -> Endpoint {
    Endpoint::Root(PortId::output(NodeId(node), 0))
}
fn at(instance: InstanceId, port: u16) -> Endpoint {
    Endpoint::Instance { instance, port }
}
fn cut(id: u32, from: Endpoint, to: Endpoint) -> (ConnectionId, BoundaryWire) {
    (ConnectionId(id), BoundaryWire { from, to })
}
fn inlet(node: u32, unit: &str) -> Alias {
    Alias {
        local: PortId::input(NodeId(node), 0),
        port_type: Port::real(unit).unwrap(),
    }
}
fn outlet(node: u32, unit: &str) -> Alias {
    Alias {
        local: PortId::output(NodeId(node), 0),
        port_type: Port::real(unit).unwrap(),
    }
}
fn canvas(draft: SubsystemDraft) -> CanvasV2 {
    let instance_positions = draft
        .instances
        .keys()
        .map(|&key| {
            let x = if key == A { -1_000_000 } else { 17 };
            (key, Position { x, y: 777 })
        })
        .collect();
    CanvasV2 {
        guid: GUID,
        draft,
        instance_positions,
    }
}
fn pid() -> CanvasV2 {
    canvas(SubsystemDraft {
        root: primitive(
            "time 0.0001 1.5\nsolver rk4\n\
             node 3 0 0 target step V 0.2 0 1\n\
             node 8 88 -48 error sum V +-\n\
             node 21 32 0 output scope V\n\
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
                inputs: BTreeMap::from([(7, inlet(17, "V"))]),
                outputs: BTreeMap::from([(48, outlet(31, "V"))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF)]),
        boundary: BTreeMap::from([
            cut(50, at(A, 48), rin(8, 1)),
            cut(3, rout(8), at(A, 7)),
            cut(22, at(A, 48), rin(21, 0)),
        ]),
    })
}
fn two_instances() -> CanvasV2 {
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
                inputs: BTreeMap::from([(70, inlet(47, "V/s"))]),
                outputs: BTreeMap::from([(3, outlet(88, "V"))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF), (B, DEF)]),
        boundary: BTreeMap::from([
            cut(1, rout(1), at(A, 70)),
            cut(2, rout(2), at(B, 70)),
            cut(3, at(A, 3), rin(3, 0)),
            cut(4, at(B, 3), rin(4, 0)),
        ]),
    })
}
fn gain(gain: &str) -> CanvasV2 {
    canvas(SubsystemDraft {
        root: primitive(
            "time 0.25 0.75\nsolver rk4\n\
             node 1 3 0 source constant V 2\n\
             node 9 9 -18 output scope V\n",
        ),
        definitions: BTreeMap::from([(
            DEF,
            Definition {
                document: primitive(&format!("node 17 -7 0 amplifier gain V {gain}\n")),
                inputs: BTreeMap::from([(1, inlet(17, "V"))]),
                outputs: BTreeMap::from([(1, outlet(17, "V"))]),
            },
        )]),
        instances: BTreeMap::from([(A, DEF)]),
        boundary: BTreeMap::from([cut(5, rout(1), at(A, 1)), cut(8, at(A, 1), rin(9, 0))]),
    })
}

fn scratch() -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for _ in 0..16 {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!(
            "typed-hierarchy-project-{}-{seq}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{e}"),
        }
    }
    panic!("no isolated synthetic test directory")
}
fn call(at: &Path, argv: &[&str], data: &[u8]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ruat"));
    let mut child = command
        .arg("workbench")
        .args(argv)
        .current_dir(at)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = child.stdin.take().unwrap().write_all(data) {
        assert_eq!(e.kind(), ErrorKind::BrokenPipe);
    }
    child.wait_with_output().unwrap()
}
fn result(output: Output, code: i32) -> Vec<u8> {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
fn reject(dir: &Path, args: &[&str], body: &[u8], code: &str) {
    let raw = result(call(dir, args, body), 2);
    let s = std::str::from_utf8(&raw).unwrap();
    assert!(
        s.starts_with(r#"{"schema":1,"status":"error","message":"#),
        "{s}"
    );
    assert!(s.contains(code), "{s}: expected {code}");
    assert!(!s.starts_with(PREFIX));
}
fn frame(archive: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut v = format!("{}\n", archive.len()).into_bytes();
    v.extend_from_slice(archive);
    v.extend_from_slice(tail);
    v
}
fn raw_archive(model: &str, canvas: &str, reference: bool) -> String {
    let mut a = SourceAssets::new(model.into()).unwrap();
    a.insert(Asset::Canvas, canvas.into()).unwrap();
    a.insert(Asset::Workspace, WORKSPACE.into()).unwrap();
    a.insert(Asset::View, VIEW.into()).unwrap();
    if reference {
        a.insert(Asset::Reference, REFERENCE.into()).unwrap();
        a.insert(Asset::Evidence, EVIDENCE.into()).unwrap();
    }
    a.encode()
}
fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}
fn run_csv(dir: &Path, source: &str, output: &str, code: i32) -> Vec<u8> {
    result(call(dir, &["run", source, output], b""), code);
    fs::read(dir.join(output).join("waveforms.csv")).unwrap()
}
fn read_canvas(dir: &Path, archive: &[u8]) -> CanvasV2 {
    let framed = result(call(dir, &["session-hierarchy-source"], archive), 0);
    CanvasV2::decode(framed.strip_prefix(PREFIX.as_bytes()).unwrap()).unwrap()
}
fn save_move(dir: &Path, authored: &CanvasV2) -> Vec<u8> {
    let bytes = authored.encode().unwrap();
    result(
        call(
            dir,
            &["session-hierarchy-save", "origin.ruaw"],
            &frame(b"", &bytes),
        ),
        0,
    );
    let original = fs::read(dir.join("origin.ruaw")).unwrap();
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);

    // Existing name is never replaced. Ordinary byte-preserving Save As,
    // then move just the one file into a new directory with no sidecar.
    reject(
        dir,
        &["session-hierarchy-save", "origin.ruaw"],
        &frame(b"", &bytes),
        "safe save refused",
    );
    result(
        call(dir, &["save-as", "origin.ruaw", "new-copy.ruaw"], b""),
        0,
    );
    fs::create_dir(dir.join("moved")).unwrap();
    fs::rename(dir.join("new-copy.ruaw"), dir.join("moved/frozen.ruaw")).unwrap();
    assert!(!dir.join("new-copy.ruaw").exists());
    assert_eq!(fs::read_dir(dir.join("moved")).unwrap().count(), 1);

    let moved = dir.join("moved");
    let snapshot = result(call(&moved, &["snapshot", "frozen.ruaw"], b""), 0);
    assert_eq!(original, snapshot);
    assert_eq!(original, fs::read(dir.join("origin.ruaw")).unwrap());
    assert_eq!(fs::read(moved.join("frozen.ruaw")).unwrap(), original);
    assert_eq!(read_canvas(&moved, &snapshot), *authored);
    snapshot
}

#[test]
fn pid_create_move_reopen_and_strict_public_cli_agree_on_all_15001_rows() {
    let dir = scratch();
    let hierarchy = pid();
    let bytes = save_move(&dir, &hierarchy);
    let moved = dir.join("moved");
    let checked = EngineeringProject::open(text(&bytes)).unwrap();
    let original_canvas = hierarchy.encode().unwrap();
    assert_eq!(
        checked.hierarchy_source().unwrap().as_bytes(),
        original_canvas
    );
    let reopened = read_canvas(&moved, &bytes);
    assert_eq!(reopened.guid, GUID);
    assert_eq!(
        reopened.instance_positions[&A],
        Position {
            x: -1_000_000,
            y: 777
        }
    );
    assert_eq!(
        reopened.draft.definitions[&DEF]
            .document
            .nodes()
            .next()
            .unwrap()
            .args[1],
        "4.625"
    );
    let projected = reopened.draft.flatten().unwrap();
    assert_eq!(
        projected.node_names[&NodeOrigin::Local(A, NodeId(17))],
        "rh_00000002_00000011"
    );
    assert_eq!(checked.source(), projected.source);

    let extracted = result(call(&moved, &["source", "frozen.ruaw"], b""), 0);
    assert_eq!(extracted, projected.source.as_bytes());
    fs::write(moved.join("checked.graph"), extracted).unwrap();
    fs::write(moved.join("independent.graph"), PID).unwrap();
    let stored = run_csv(&moved, "frozen.ruaw", "stored-out", 3);
    assert_eq!(stored, run_csv(&moved, "checked.graph", "checked-out", 3));
    assert_eq!(
        stored,
        run_csv(&moved, "independent.graph", "independent-out", 3)
    );
    let mut rows = text(&stored).lines();
    assert_eq!(rows.next(), Some("time_s,output_V"));
    assert_eq!(rows.clone().count(), 15_001);
    for row in rows {
        let (t, y) = row.split_once(',').unwrap();
        let t = t.parse::<f64>().unwrap();
        let y = y.parse::<f64>().unwrap();
        let u = (t - 0.2).max(0.);
        let expected = 1. - (-3. * u).exp() / 3. - 2. * (-6. * u).exp() / 3.;
        assert!((y - expected).abs() <= 1e-4, "t={t} y={y}");
    }
}

#[test]
fn two_stateful_instances_reopen_from_one_artifact_with_signed_pointwise_outputs() {
    let dir = scratch();
    let authored = two_instances();
    let bytes = save_move(&dir, &authored);
    let moved = dir.join("moved");
    let d = read_canvas(&moved, &bytes);
    let names = d.draft.flatten().unwrap().node_names;
    let local_a = &names[&NodeOrigin::Local(A, NodeId(99))];
    let local_b = &names[&NodeOrigin::Local(B, NodeId(99))];
    assert_ne!(local_a, local_b);
    let primary = result(call(&moved, &["source", "frozen.ruaw"], b""), 0);
    fs::write(moved.join("same.graph"), primary).unwrap();
    let waves = run_csv(&moved, "frozen.ruaw", "archive", 3);
    assert_eq!(waves, run_csv(&moved, "same.graph", "strict", 3));
    let mut rows = text(&waves).lines();
    let names: Vec<_> = rows.next().unwrap().split(',').collect();
    let get = |name: &str| names.iter().position(|s| *s == name).unwrap();
    let (ra, rb, la, lb) = (
        get("voltage_a_V"),
        get("voltage_b_V"),
        get(&format!("{local_a}_V")),
        get(&format!("{local_b}_V")),
    );
    assert_eq!(rows.clone().count(), 9);
    for (i, row) in rows.enumerate() {
        let values: Vec<f64> = row.split(',').map(|s| s.parse().unwrap()).collect();
        let t = values[0];
        assert_eq!(t, i as f64 * 0.125);
        assert_eq!(values[ra].to_bits(), values[la].to_bits());
        assert_eq!(values[rb].to_bits(), values[lb].to_bits());
        assert!((values[ra] - (t - 0.25).max(0.)).abs() <= 2e-14);
        assert!((values[rb] - (-2. * (t - 0.5).max(0.))).abs() <= 2e-14);
    }
}

#[test]
fn reference_stays_byte_exact_for_same_canonical_model_and_explicit_detach_only_for_changed_model()
{
    let dir = scratch();
    let original = gain("3");
    let canonical = original.draft.flatten().unwrap().source;
    let decorated = format!(
        "\u{feff}# harmless retained comment\r\n{}",
        canonical.replace('\n', "\r\n")
    );
    let archive = raw_archive(&decorated, text(&original.encode().unwrap()), true);
    fs::write(dir.join("original.ruaw"), &archive).unwrap();
    let mut moved = original.clone();
    moved.instance_positions.get_mut(&A).unwrap().y = -456;
    let body = frame(archive.as_bytes(), &moved.encode().unwrap());

    for (dest, explicit) in [("layout.ruaw", false), ("layout-flag.ruaw", true)] {
        let mut args = vec!["session-hierarchy-save", dest];
        if explicit {
            args.push("--detach-reference");
        }
        result(call(&dir, &args, &body), 0);
        let saved = fs::read_to_string(dir.join(dest)).unwrap();
        let old = EngineeringProject::open(&archive).unwrap();
        let new = EngineeringProject::open(&saved).unwrap();
        for key in [
            Asset::Model,
            Asset::Reference,
            Asset::Evidence,
            Asset::Workspace,
            Asset::View,
        ] {
            assert_eq!(new.assets().get(key), old.assets().get(key), "{key:?}");
        }
        assert_eq!(read_canvas(&dir, saved.as_bytes()), moved);
    }
    assert_eq!(
        text(&run_csv(&dir, "layout.ruaw", "reference-out", 0)),
        REFERENCE
    );

    let changed = gain("4");
    let body = frame(archive.as_bytes(), &changed.encode().unwrap());
    reject(
        &dir,
        &["session-hierarchy-save", "no-detach.ruaw"],
        &body,
        "P_CANVAS_REFERENCE",
    );
    assert!(!dir.join("no-detach.ruaw").exists());
    result(
        call(
            &dir,
            &[
                "session-hierarchy-save",
                "changed.ruaw",
                "--detach-reference",
            ],
            &body,
        ),
        0,
    );
    let changed_file = fs::read_to_string(dir.join("changed.ruaw")).unwrap();
    let saved = EngineeringProject::open(&changed_file).unwrap();
    assert_eq!(saved.assets().get(Asset::Reference), None);
    assert_eq!(saved.assets().get(Asset::Evidence), None);
    assert_eq!(saved.assets().get(Asset::Workspace), Some(WORKSPACE));
    assert_eq!(saved.assets().get(Asset::View), Some(VIEW));
    assert_eq!(
        text(&run_csv(&dir, "changed.ruaw", "changed-out", 3)),
        "time_s,output_V\n0,8\n0.25,8\n0.5,8\n0.75,8\n"
    );

    let lexical = gain("3.0");
    reject(
        &dir,
        &["session-hierarchy-save", "lexical.ruaw"],
        &frame(archive.as_bytes(), &lexical.encode().unwrap()),
        "P_CANVAS_REFERENCE",
    );
    assert!(!dir.join("lexical.ruaw").exists());
    assert_eq!(
        fs::read_to_string(dir.join("original.ruaw")).unwrap(),
        archive
    );
}

#[test]
fn strict_mismatches_unknown_hierarchy_and_invalid_utf8_refuse_every_project_route_before_output() {
    let dir = scratch();
    let c = gain("3");
    let canvas = c.encode().unwrap();
    let canonical = c.draft.flatten().unwrap().source;
    let projected_alias = canonical.replace("gain V 3", "gain V 3.0");
    assert_ne!(projected_alias, canonical);
    let mismatch = raw_archive(&projected_alias, text(&canvas), false);
    fs::write(dir.join("mismatch.ruaw"), &mismatch).unwrap();
    for (args, body) in [
        (vec!["snapshot", "mismatch.ruaw"], vec![]),
        (vec!["inspect", "mismatch.ruaw"], vec![]),
        (vec!["source", "mismatch.ruaw"], vec![]),
        (vec!["run", "mismatch.ruaw", "result"], vec![]),
        (vec!["save-as", "mismatch.ruaw", "copy.ruaw"], vec![]),
        (
            vec![
                "save-edit",
                "mismatch.ruaw",
                "edit.ruaw",
                "--detach-reference",
            ],
            canonical.as_bytes().to_vec(),
        ),
        (
            vec!["session-run", "session-result"],
            mismatch.as_bytes().to_vec(),
        ),
        (
            vec!["session-hierarchy-source"],
            mismatch.as_bytes().to_vec(),
        ),
        (vec!["session-canvas-source"], mismatch.as_bytes().to_vec()),
        (
            vec![
                "session-hierarchy-save",
                "override.ruaw",
                "--detach-reference",
            ],
            frame(mismatch.as_bytes(), &canvas),
        ),
    ] {
        reject(&dir, &args, &body, "P_CANVAS_HIERARCHY_MISMATCH");
    }
    for name in [
        "result",
        "copy.ruaw",
        "edit.ruaw",
        "session-result",
        "override.ruaw",
    ] {
        assert!(!dir.join(name).exists());
    }
    assert_eq!(
        fs::read_to_string(dir.join("mismatch.ruaw")).unwrap(),
        mismatch
    );
    fs::write(dir.join("mismatch.graph"), projected_alias).unwrap();
    fs::write(dir.join("canvas.txt"), &canvas).unwrap();
    reject(
        &dir,
        &[
            "pack",
            "mismatch.graph",
            "packed.ruaw",
            "--canvas",
            "canvas.txt",
        ],
        b"",
        "P_CANVAS_HIERARCHY_MISMATCH",
    );
    assert!(!dir.join("packed.ruaw").exists());

    for bad in [
        text(&canvas).replacen("ruat-graph-document 2", "ruat-graph-document 12", 1),
        text(&canvas).replacen("ruat-graph-document 2", "ruat-graph-document 02", 1),
        format!("\u{feff}{}", text(&canvas)),
        "ruat-graph-document 2\nnext 1 1\n".into(),
        text(&canvas).replacen("wire 5 r", "wire 5 d", 1),
    ] {
        let invalid = raw_archive(&canonical, &bad, false);
        reject(
            &dir,
            &["session-inspect"],
            invalid.as_bytes(),
            "P_CANVAS_HIERARCHY",
        );
        reject(
            &dir,
            &["session-run", "bad-out"],
            invalid.as_bytes(),
            "P_CANVAS_HIERARCHY",
        );
        assert!(!dir.join("bad-out").exists());
    }
    let mut invalid_utf8 = canvas.clone();
    invalid_utf8[1] = 0xff;
    reject(
        &dir,
        &["session-hierarchy-save", "invalid.ruaw"],
        &frame(b"", &invalid_utf8),
        "UTF-8",
    );
    assert!(!dir.join("invalid.ruaw").exists());
}

#[test]
fn wrong_project_guid_old_edit_paths_and_legacy_opaque_raw_are_distinct() {
    let dir = scratch();
    let authored = gain("3");
    let canvas = authored.encode().unwrap();
    let source = authored.draft.flatten().unwrap().source;
    let strict = raw_archive(&source, text(&canvas), false);
    let plain_canvas = GraphDocument::import_graph(&source).unwrap().encode();
    reject(
        &dir,
        &["session-source-framed"],
        strict.as_bytes(),
        "P_CANVAS_HIERARCHY_CLIENT",
    );
    reject(
        &dir,
        &["session-canvas-source"],
        strict.as_bytes(),
        "P_CANVAS_HIERARCHY_CLIENT",
    );
    reject(
        &dir,
        &[
            "session-canvas-save",
            "downgrade.ruaw",
            "--detach-reference",
        ],
        &frame(strict.as_bytes(), plain_canvas.as_bytes()),
        "P_CANVAS_HIERARCHY_CLIENT",
    );
    reject(
        &dir,
        &["session-edit", "edit.ruaw", "--detach-reference"],
        &frame(strict.as_bytes(), source.as_bytes()),
        "P_CANVAS_HIERARCHY_CLIENT",
    );
    let alternate = &mut authored.clone();
    alternate.guid.0[1] ^= 8;
    reject(
        &dir,
        &["session-hierarchy-save", "other.ruaw", "--detach-reference"],
        &frame(strict.as_bytes(), &alternate.encode().unwrap()),
        "P_CANVAS_HIERARCHY_GUID",
    );

    for legacy_text in [
        "ruat-graph-document 9\nnext 1 1\n",
        "foreign Canvas\n",
        "ruat-graph-document 1\nmalformed\n",
    ] {
        let a = raw_archive(&source, legacy_text, false);
        let open = EngineeringProject::open(&a).unwrap();
        assert_eq!(open.encode(), a);
        assert_eq!(open.hierarchy_source(), None);
        let p = result(call(&dir, &["session-run"], a.as_bytes()), 3);
        assert!(text(&p).contains("ruat-workbench-run"));
        reject(
            &dir,
            &["session-hierarchy-source"],
            a.as_bytes(),
            "P_CANVAS_HIERARCHY_SOURCE",
        );
        reject(
            &dir,
            &[
                "session-hierarchy-save",
                "legacy-replace.ruaw",
                "--detach-reference",
            ],
            &frame(a.as_bytes(), &canvas),
            "P_CANVAS_HIERARCHY_BASE",
        );
    }
    for name in [
        "downgrade.ruaw",
        "edit.ruaw",
        "other.ruaw",
        "legacy-replace.ruaw",
    ] {
        assert!(!dir.join(name).exists());
    }
}
