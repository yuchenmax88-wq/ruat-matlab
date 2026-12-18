use super::container::bind;
use ruat::exchange::mlx_headers::inspect_mlx;
use std::{
    io::{self, Cursor, Read, Seek, SeekFrom},
    ops::Range,
};

struct Traced {
    bytes: Cursor<Vec<u8>>,
    reads: Vec<Range<u64>>,
}
impl Read for Traced {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let from = self.bytes.position();
        let n = self.bytes.read(buf)?;
        self.reads.push(from..from + n as u64);
        Ok(n)
    }
}
impl Seek for Traced {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(pos)
    }
}
fn load() -> Vec<u8> {
    // Test harness must first match the official donor SHA and pass the path.
    let origin = std::env::var_os("RUAT_TRANSPORT_WITNESS").expect("pin the verified fixture");
    let b = std::fs::read(origin).unwrap();
    assert_eq!(b.len(), 49_258);
    b
}
fn covered(reads: &[Range<u64>], span: &Range<u64>) -> usize {
    reads
        .iter()
        .map(|range| {
            range
                .end
                .min(span.end)
                .saturating_sub(range.start.max(span.start)) as usize
        })
        .sum()
}
#[test]
#[ignore = "requires an authenticated, separately supplied RUAT_TRANSPORT_WITNESS"]
fn genuine_carrier_body_bounds_and_opaque_exclusions() {
    let b = load();
    let len = b.len() as u64;
    let relation_pkg = ["[Content_Types].xml", "_rels/.rels"];
    let relation_parts = [
        "simulink/_rels/blockdiagram.xml.rels",
        "simulink/_rels/configSetInfo.xml.rels",
        "simulink/blockdiagram.xml",
        "simulink/configSetInfo.xml",
        "metadata/mwcorePropertiesReleaseInfo.xml",
    ];
    let model_parts = [
        "simulink/systems/system_root.xml",
        "simulink/configSet0.xml",
        "simulink/bddefaults.xml",
        "simulink/modelDictionary.xml",
        "simulink/ScheduleCore.xml",
        "simulink/graphicalInterface.json",
    ];
    let p = inspect_mlx(&mut Cursor::new(&b), len).unwrap();
    let mut reader = Traced {
        bytes: Cursor::new(b),
        reads: vec![],
    };
    let mut c = bind(&mut reader, len).unwrap();
    assert!(
        c.read_model()
            .unwrap_err()
            .to_string()
            .contains("stage-order")
    );
    assert!(
        c.read_links()
            .unwrap_err()
            .to_string()
            .contains("stage-order")
    );
    let pkg = c.read_package().unwrap();
    let links = c.read_links().unwrap();
    let model = c.read_model().unwrap();
    assert!(
        c.read_package()
            .unwrap_err()
            .to_string()
            .contains("stage-order")
    );
    assert_eq!(model[0].len(), 1147);
    assert_eq!(model[1].len(), 38_023);
    assert_eq!(
        pkg.iter()
            .chain(links.iter())
            .chain(model.iter())
            .map(Vec::len)
            .sum::<usize>(),
        48_088
    );
    for member in &p.entries {
        let span = member.member_start..member.member_end_exclusive;
        let selected = relation_pkg
            .into_iter()
            .chain(relation_parts)
            .chain(model_parts)
            .any(|x| x == member.name);
        let n = covered(&reader.reads, &span);
        assert_eq!(
            n,
            if selected {
                member.compressed_size as usize
            } else {
                0
            },
            "{}",
            member.name
        );
    }
}
#[test]
#[ignore = "requires an authenticated, separately supplied RUAT_TRANSPORT_WITNESS"]
fn reject_creator_attributes_before_body() {
    let mut b = load();
    let len = b.len() as u64;
    let p = inspect_mlx(&mut Cursor::new(&b), len).unwrap();
    let i = p
        .entries
        .iter()
        .find(|e| e.name == "simulink/systems/system_root.xml")
        .unwrap();
    let k = i.central_offset as usize + 4;
    b[k..k + 2].copy_from_slice(&[0x2d, 0x13]);
    let mut reader = Traced {
        bytes: Cursor::new(b),
        reads: vec![],
    };
    let Err(err) = bind(&mut reader, len) else {
        panic!("wrong creator accepted");
    };
    assert!(err.to_string().contains("r2024b-creator-attributes"));
    for h in p.entries {
        assert_eq!(
            covered(&reader.reads, &(h.member_start..h.member_end_exclusive)),
            0
        );
    }
}
#[test]
#[ignore = "requires an authenticated, separately supplied RUAT_TRANSPORT_WITNESS"]
fn reject_stored_config_crc_after_only_selected_bytes() {
    let mut b = load();
    let len = b.len() as u64;
    let p = inspect_mlx(&mut Cursor::new(&b), len).unwrap();
    let i = p
        .entries
        .iter()
        .find(|e| e.name == "simulink/configSet0.xml")
        .unwrap();
    assert_eq!(i.method, 0);
    b[i.member_start as usize + 30] ^= 1;
    let mut reader = Traced {
        bytes: Cursor::new(b),
        reads: vec![],
    };
    let mut c = bind(&mut reader, len).unwrap();
    c.read_package().unwrap();
    c.read_links().unwrap();
    assert!(
        c.read_model()
            .unwrap_err()
            .to_string()
            .contains("P_SLX_STORAGE simulink/configSet0.xml body-crc")
    );
    for n in [
        "metadata/coreProperties.xml",
        "metadata/mwcoreProperties.xml",
        "metadata/mwcorePropertiesExtension.xml",
        "simulink/ScheduleEditor.xml",
        "simulink/windowsInfo.xml",
    ] {
        let h = p.entries.iter().find(|e| e.name == n).unwrap();
        assert_eq!(
            covered(&reader.reads, &(h.member_start..h.member_end_exclusive)),
            0
        );
    }
}

fn change(bytes: &[u8], old: &str, replacement: &str) -> Vec<u8> {
    let text = std::str::from_utf8(bytes).unwrap();
    assert_eq!(text.matches(old).count(), 1);
    text.replacen(old, replacement, 1).into_bytes()
}

#[test]
#[ignore = "requires an authenticated, separately supplied RUAT_TRANSPORT_WITNESS"]
fn genuine_closed_metadata_tables_and_independent_refusals() {
    use super::wire::{check_link_tables, check_package};
    let b = load();
    let len = b.len() as u64;
    let mut f = Cursor::new(b);
    let mut c = bind(&mut f, len).unwrap();
    let [types, root] = c.read_package().unwrap();
    let [diagram, cfg, ..] = c.read_links().unwrap();
    check_link_tables(check_package(&types, &root).unwrap(), &diagram, &cfg).unwrap();
    // Relationship content negative tests deliberately leave carrier geometry out of scope.
    let x = change(
        &diagram,
        "http://schemas.mathworks.com/simulink/2010/relationships/system",
        "http://schemas.mathworks.com/simulink/2010/relationships/blockDiagram",
    );
    let Err(e) = check_link_tables(check_package(&types, &root).unwrap(), &x, &cfg) else {
        panic!("category substituted");
    };
    assert_eq!(
        (e.class, e.reason),
        ("RELATION", "unrecognized-relationship")
    );
    let x = change(
        &diagram,
        "Target=\"systems/system_root.xml\"",
        "Target=\"systems/system_root.xml\" TargetMode=\"External\"",
    );
    let Err(e) = check_link_tables(check_package(&types, &root).unwrap(), &x, &cfg) else {
        panic!("external target accepted");
    };
    assert_eq!(e.class, "RELATION");
    let x = change(&root, "Id=\"rId4\"", "Id=\"rId3\"");
    let Err(e) = check_package(&types, &x) else {
        panic!("duplicate id accepted");
    };
    assert_eq!(
        (e.class, e.reason),
        ("RELATION", "duplicate-relationship-id")
    );
    let x = change(
        &types,
        "application/vnd.mathworks.simulink.configSet+xml",
        "application/xml",
    );
    let Err(e) = check_package(&x, &root) else {
        panic!("wrong media type accepted");
    };
    assert_eq!(
        (e.class, e.reason),
        ("CONTENT_TYPE", "unrecognized-content-type")
    );
}

#[test]
#[ignore = "requires an authenticated, separately supplied RUAT_TRANSPORT_WITNESS"]
fn genuine_limited_system_and_auxiliary_records_plus_refusals() {
    use super::aux::{self, ScalarSystem};
    use super::wire::{check_link_tables, check_package};
    let b = load();
    let len = b.len() as u64;
    let mut f = Cursor::new(b);
    let mut cat = bind(&mut f, len).unwrap();
    let [types, root] = cat.read_package().unwrap();
    let pkg = check_package(&types, &root).unwrap();
    let [diagram_rels, config_rels, diagram, info, release] = cat.read_links().unwrap();
    check_link_tables(pkg, &diagram_rels, &config_rels).unwrap();
    aux::diagram(&diagram).unwrap();
    aux::config_info(&info).unwrap();
    aux::release(&release).unwrap();
    let [system, _config, defaults, dictionary, schedule, interface] = cat.read_model().unwrap();
    assert_eq!(
        aux::scalar_system(&system).unwrap(),
        ScalarSystem {
            constant: 2,
            gain: -3,
            rectangles: [[30, 36, 60, 64], [110, 36, 140, 64], [190, 40, 220, 60]]
        }
    );
    let variant = change(
        &system,
        ">2</P>\n    <P Name=\"OutDataTypeStr\">double</P>",
        ">7</P>\n    <P Name=\"OutDataTypeStr\">double</P>",
    );
    assert_eq!(aux::scalar_system(&variant).unwrap().constant, 7);
    aux::defaults(&defaults).unwrap();
    aux::dictionary(&dictionary).unwrap();
    aux::schedule(&schedule).unwrap();
    aux::interface(&interface).unwrap();
    assert_eq!(
        aux::scalar_system(&change(&system, "3#in:1", "1#in:1"))
            .unwrap_err()
            .reason,
        "unexpected-model-affecting-record"
    );
    assert_eq!(
        aux::scalar_system(&change(
            &system,
            "BlockType=\"Outport\"",
            "BlockType=\"Scope\""
        ))
        .unwrap_err()
        .reason,
        "unexpected-model-affecting-record"
    );
    assert_eq!(
        aux::scalar_system(&change(&system, ">-3</P>", ">-3+1</P>"))
            .unwrap_err()
            .reason,
        "invalid-typed-literal"
    );
    assert!(
        aux::defaults(&change(
            &defaults,
            "SelfModifiable=\"off\"",
            "SelfModifiable=\"on\""
        ))
        .is_err()
    );
    assert!(
        aux::dictionary(&change(
            &dictionary,
            "</System>",
            "<Entry>unlisted</Entry></System>"
        ))
        .is_err()
    );
    assert!(
        aux::schedule(&change(
            &schedule,
            "<explicit>false</explicit>",
            "<explicit>true</explicit>"
        ))
        .is_err()
    );
    assert!(
        aux::interface(&change(
            &interface,
            "\"DimensionsExpr\":\"[1]\"",
            "\"DimensionsExpr\":\"[2]\""
        ))
        .is_err()
    );
    assert!(aux::diagram(&change(&diagram, "Ref=\"system_root\"", "Ref=\"nested\"")).is_err());
    assert!(aux::config_info(&change(&info, "Active=\"true\"", "Active=\"false\"")).is_err());
    assert!(
        aux::release(&change(
            &release,
            "<release>R2024b</release>",
            "<release>R2025a</release>"
        ))
        .is_err()
    );
}

#[test]
#[ignore = "requires an authenticated, separately supplied RUAT_TRANSPORT_WITNESS"]
fn genuine_config_profile_and_exec_refusals() {
    use super::aux;
    let b = load();
    let len = b.len() as u64;
    let mut f = Cursor::new(b);
    let mut c = bind(&mut f, len).unwrap();
    c.read_package().unwrap();
    c.read_links().unwrap();
    let [_, config, ..] = c.read_model().unwrap();
    aux::config(&config).unwrap();
    let spaced = change(&config, "  <Object Version=", "\n    <Object Version=");
    aux::config(&spaced).unwrap();
    let changed = change(&config, "Name=\"MaxOrder\">5", "Name=\"MaxOrder\">6");
    assert_eq!(
        aux::config(&changed).unwrap_err().reason,
        "unexpected-config-record"
    );
    assert_eq!(
        aux::config(&change(
            &config,
            "Name=\"LoadExternalInput\">off",
            "Name=\"LoadExternalInput\">on"
        ))
        .unwrap_err()
        .reason,
        "unsupported-effective-settings"
    );
    assert_eq!(
        aux::config(&change(
            &config,
            "<P Name=\"SimCustomSourceCode\"/>",
            "<P Name=\"SimCustomSourceCode\">inert test literal</P>"
        ))
        .unwrap_err()
        .reason,
        "nonempty-or-missing-code-field"
    );
    assert_eq!(
        aux::config(&change(
            &config,
            "Name=\"StopTime\">3",
            "Name=\"StopTime\">4"
        ))
        .unwrap_err()
        .reason,
        "unsupported-effective-settings"
    );
}
