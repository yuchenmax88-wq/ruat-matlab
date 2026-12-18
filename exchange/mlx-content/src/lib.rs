//! Explicit, passive text projection from a bounded MATLAB Live Script profile.
#![forbid(unsafe_code)]

#[path = "../../slx-r2024b/src/pipeline/opc_token.rs"]
mod opc_token;

use ruat::exchange::mlx_headers::{Member as Header, inspect_mlx};
use ruat_slx_members::{Member, decode_members};
use std::{
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
};

const TYPES: &str = "[Content_Types].xml";
const RELS: &str = "_rels/.rels";
const DOCUMENT: &str = "matlab/document.xml";
const INPUT_LIMIT: u64 = 1 << 20;
const PART_LIMIT: usize = 16_384;
const IGNORE: [&str; 5] = [
    "matlab/output.xml",
    "metadata/coreProperties.xml",
    "metadata/mwcoreProperties.xml",
    "metadata/mwcorePropertiesExtension.xml",
    "metadata/mwcorePropertiesReleaseInfo.xml",
];
const ROLES: [&str; 8] = [
    TYPES, RELS, DOCUMENT, IGNORE[0], IGNORE[1], IGNORE[2], IGNORE[3], IGNORE[4],
];
type Result<T> = std::result::Result<T, String>;
type ManifestRow<'a> = (&'a str, &'a [(&'a str, &'a str)]);

#[derive(Debug)]
pub struct Preview {
    pub code: String,
    pub code_span: Range<usize>,
    pub ignored_members: [&'static str; 5],
}

fn fail(role: &str, issue: &str) -> String {
    format!("P_MLX_TEXT {role}: {issue}")
}

fn read_at(reader: &mut (impl Read + Seek), at: u64, dst: &mut [u8]) -> io::Result<()> {
    if reader.seek(SeekFrom::Start(at))? != at {
        return Err(io::ErrorKind::InvalidData.into());
    }
    reader.read_exact(dst)
}

fn decode(reader: &mut (impl Read + Seek), h: &Header, role: &str) -> Result<Vec<u8>> {
    let packed = h.compressed_size as usize;
    let expanded = h.expanded_size as usize;
    if packed == 0 || expanded == 0 || packed > PART_LIMIT || expanded > PART_LIMIT {
        return Err(fail(role, "member limit"));
    }
    let mut data = vec![0; packed];
    read_at(reader, h.member_start, &mut data).map_err(|_| fail(role, "short member read"))?;
    let mut decoded = decode_members(
        &data,
        &[Member {
            body: 0..packed,
            packed,
            expanded,
            method: h.method,
            crc32: h.header_crc32,
        }],
    )
    .map_err(|e| fail(role, &format!("payload {:?}", e.fault)))?;
    decoded
        .pop()
        .ok_or_else(|| fail(role, "empty decoder result"))
}

fn role_element(
    el: &opc_token::Element<'_>,
    name: &str,
    attrs: &[(&str, &str)],
    leaf: bool,
) -> bool {
    el.name.text == name
        && el.closing.is_none() == leaf
        && !el.opening.is_empty()
        && el.attrs.len() == attrs.len()
        && attrs.iter().all(|(k, v)| {
            el.attrs
                .iter()
                .any(|a| a.name.text == *k && a.value.text == *v && a.name.at < a.value.at)
        })
}

fn verify_table(
    role: &str,
    bytes: &[u8],
    root: &str,
    ns: &str,
    rows: &[ManifestRow<'_>],
) -> Result<()> {
    let d = opc_token::parse(bytes)
        .map_err(|e| fail(role, &format!("{} at byte {}", e.reason, e.at)))?;
    if bytes.starts_with(&[0xef, 0xbb, 0xbf])
        || !d.declaration.is_some_and(|p| p.start == 0)
        || !role_element(&d.root, root, &[("xmlns", ns)], false)
        || d.children.len() != rows.len()
    {
        return Err(fail(role, "unsupported manifest profile"));
    }
    if rows.iter().any(|(name, attrs)| {
        d.children
            .iter()
            .filter(|e| role_element(e, name, attrs, true))
            .count()
            != 1
    }) {
        return Err(fail(role, "unsupported or ambiguous manifest record"));
    }
    Ok(())
}

fn manifests(types: &[u8], rels: &[u8]) -> Result<()> {
    verify_table(
        TYPES,
        types,
        "Types",
        "http://schemas.openxmlformats.org/package/2006/content-types",
        &[
            (
                "Default",
                &[
                    (
                        "ContentType",
                        "application/vnd.openxmlformats-package.relationships+xml",
                    ),
                    ("Extension", "rels"),
                ],
            ),
            (
                "Default",
                &[
                    (
                        "ContentType",
                        "application/vnd.mathworks.matlab.code.document+xml",
                    ),
                    ("Extension", "xml"),
                ],
            ),
            (
                "Override",
                &[
                    ("ContentType", "text/xml"),
                    ("PartName", "/matlab/output.xml"),
                ],
            ),
            (
                "Override",
                &[
                    (
                        "ContentType",
                        "application/vnd.openxmlformats-package.core-properties+xml",
                    ),
                    ("PartName", "/metadata/coreProperties.xml"),
                ],
            ),
            (
                "Override",
                &[
                    (
                        "ContentType",
                        "application/vnd.mathworks.package.coreProperties+xml",
                    ),
                    ("PartName", "/metadata/mwcoreProperties.xml"),
                ],
            ),
            (
                "Override",
                &[
                    (
                        "ContentType",
                        "application/vnd.mathworks.package.corePropertiesExtension+xml",
                    ),
                    ("PartName", "/metadata/mwcorePropertiesExtension.xml"),
                ],
            ),
            (
                "Override",
                &[
                    (
                        "ContentType",
                        "application/vnd.mathworks.package.corePropertiesReleaseInfo+xml",
                    ),
                    ("PartName", "/metadata/mwcorePropertiesReleaseInfo.xml"),
                ],
            ),
        ],
    )?;
    verify_table(
        RELS,
        rels,
        "Relationships",
        "http://schemas.openxmlformats.org/package/2006/relationships",
        &[
            (
                "Relationship",
                &[
                    ("Id", "rId1"),
                    ("Target", DOCUMENT),
                    (
                        "Type",
                        "http://schemas.mathworks.com/matlab/code/2013/relationships/document",
                    ),
                ],
            ),
            (
                "Relationship",
                &[
                    ("Id", "rId2"),
                    ("Target", IGNORE[0]),
                    (
                        "Type",
                        "http://schemas.mathworks.com/matlab/code/2013/relationships/output",
                    ),
                ],
            ),
            (
                "Relationship",
                &[
                    ("Id", "rId3"),
                    ("Target", IGNORE[2]),
                    (
                        "Type",
                        "http://schemas.mathworks.com/package/2012/relationships/coreProperties",
                    ),
                ],
            ),
            (
                "Relationship",
                &[
                    ("Id", "rId4"),
                    ("Target", IGNORE[3]),
                    (
                        "Type",
                        "http://schemas.mathworks.com/package/2014/relationships/corePropertiesExtension",
                    ),
                ],
            ),
            (
                "Relationship",
                &[
                    ("Id", "rId5"),
                    ("Target", IGNORE[4]),
                    (
                        "Type",
                        "http://schemas.mathworks.com/package/2019/relationships/corePropertiesReleaseInfo",
                    ),
                ],
            ),
            (
                "Relationship",
                &[
                    ("Id", "rId6"),
                    ("Target", IGNORE[1]),
                    (
                        "Type",
                        "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
                    ),
                ],
            ),
        ],
    )
}

fn code_text(doc: &[u8]) -> Result<Preview> {
    // Intentionally only the observed envelope. Do not recover XML objects:
    // one fixed WordprocessingML code run, one CDATA node, no mixed markup.
    const OPEN: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
        r#"<w:body><w:p><w:pPr><w:pStyle w:val="code"/></w:pPr><w:r><w:t><![CDATA["#
    );
    const CLOSE: &str = "]]></w:t></w:r></w:p></w:body></w:document>";
    let raw = std::str::from_utf8(doc).map_err(|_| fail(DOCUMENT, "invalid UTF-8"))?;
    let code = raw
        .strip_prefix(OPEN)
        .and_then(|s| s.strip_suffix(CLOSE))
        .ok_or_else(|| fail(DOCUMENT, "unsupported WordprocessingML code envelope"))?;
    if code.is_empty() || code.len() > 4096 || code.contains("]]>") || code.chars().any(|c|
        (c.is_control() && c!='\n' && c!='\t') ||
         matches!(c, '\u{fffe}' | '\u{ffff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return Err(fail(DOCUMENT,"unsupported code text"));
    }
    Ok(Preview {
        code: code.to_owned(),
        code_span: OPEN.len()..OPEN.len() + code.len(),
        ignored_members: IGNORE,
    })
}

pub fn preview(reader: &mut (impl Read + Seek), len: u64) -> Result<Preview> {
    if len > INPUT_LIMIT {
        return Err(fail("package", "input limit"));
    }
    let m = inspect_mlx(reader, len)
        .map_err(|e| fail("package", &format!("{} at byte {}", e.reason, e.offset)))?;
    if m.entries.len() != ROLES.len() {
        return Err(fail("package", "member roster"));
    }
    for role in ROLES {
        let h = m
            .entries
            .iter()
            .find(|h| h.name == role)
            .ok_or_else(|| fail(role, "missing member"))?;
        let mut c = [0; 46];
        read_at(reader, h.central_offset, &mut c)
            .map_err(|_| fail(role, "short central header"))?;
        if h.local_version != if role == TYPES { 20 } else { 45 }
            || h.central_version != 20
            || h.flags != 0
            || h.method != 8
            || (role == TYPES && h.local_marker_offset.is_some())
            || (role != TYPES && h.local_marker_offset.is_none())
            || c[4..6] != [0, 0]
            || c[36..42] != [1, 0, 0, 0, 0, 0]
            || h.member_start.checked_add(u64::from(h.compressed_size))
                != Some(h.member_end_exclusive)
            || h.member_end_exclusive > m.central_offset
        {
            return Err(fail(role, "unsupported member profile"));
        }
    }
    let find = |role| {
        m.entries
            .iter()
            .find(|h| h.name == role)
            .ok_or_else(|| fail(role, "missing member"))
    };
    let types = decode(reader, find(TYPES)?, TYPES)?;
    let rels = decode(reader, find(RELS)?, RELS)?;
    manifests(&types, &rels)?;
    let doc = decode(reader, find(DOCUMENT)?, DOCUMENT)?;
    code_text(&doc)
}
