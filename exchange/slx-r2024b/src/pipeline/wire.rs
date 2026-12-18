//! Closed content-type and relationship tables. No model content or target resolution.
use super::{
    opc_token::{self, Document, Element},
    wire_expected::{CONFIG, DEFAULT, DIAGRAM, OVERRIDE, ROOT},
};
use std::collections::BTreeSet;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Error {
    pub(super) class: &'static str,
    pub(super) part: &'static str,
    pub(super) at: usize,
    pub(super) reason: &'static str,
}
type Result<T> = std::result::Result<T, Error>;
fn no(class: &'static str, part: &'static str, at: usize, reason: &'static str) -> Error {
    Error {
        class,
        part,
        at,
        reason,
    }
}
fn parse<'a>(
    data: &'a [u8],
    class: &'static str,
    part: &'static str,
    root: &str,
    ns: &str,
) -> Result<Document<'a>> {
    let d = opc_token::parse(data).map_err(|p| no(class, part, p.at, p.reason))?;
    if d.declaration.is_none()
        || d.root.name.text != root
        || d.root.closing.is_none()
        || d.root.attrs.len() != 1
        || d.root.attrs[0].name.text != "xmlns"
        || d.root.attrs[0].value.text != ns
    {
        return Err(no(
            class,
            part,
            d.root.opening.start,
            "closed-document-root",
        ));
    }
    Ok(d)
}
fn vals<'a, const N: usize>(
    c: &Element<'a>,
    keys: [&str; N],
    class: &'static str,
    part: &'static str,
) -> Result<[&'a str; N]> {
    if c.closing.is_some() || c.attrs.len() != N {
        return Err(no(class, part, c.opening.start, "closed-entry-attributes"));
    }
    let mut out = [""; N];
    for (v, key) in out.iter_mut().zip(keys) {
        *v = c
            .attrs
            .iter()
            .find(|a| a.name.text == key)
            .map(|a| a.value.text)
            .ok_or_else(|| no(class, part, c.opening.start, "closed-entry-attributes"))?;
    }
    Ok(out)
}
fn content(x: &[u8]) -> Result<()> {
    let class = "CONTENT_TYPE";
    let part = "[Content_Types].xml";
    let d = parse(
        x,
        class,
        part,
        "Types",
        "http://schemas.openxmlformats.org/package/2006/content-types",
    )?;
    let mut defs = BTreeSet::new();
    let mut ovrs = BTreeSet::new();
    for c in &d.children {
        let (fields, want, seen) = match c.name.text {
            "Default" => (
                vals(c, ["Extension", "ContentType"], class, part)?,
                &DEFAULT[..],
                &mut defs,
            ),
            "Override" => (
                vals(c, ["PartName", "ContentType"], class, part)?,
                &OVERRIDE[..],
                &mut ovrs,
            ),
            _ => return Err(no(class, part, c.opening.start, "unknown-entry")),
        };
        let [key, value] = fields;
        if !seen.insert(key) {
            return Err(no(class, part, c.opening.start, "duplicate-key"));
        }
        if !want.contains(&(key, value)) {
            return Err(no(
                class,
                part,
                c.opening.start,
                "unrecognized-content-type",
            ));
        }
    }
    if defs.len() != DEFAULT.len() || ovrs.len() != OVERRIDE.len() {
        return Err(no(
            class,
            part,
            d.root.opening.start,
            "missing-content-type",
        ));
    }
    Ok(())
}
fn relation(x: &[u8], part: &'static str, want: &[(&str, &str, &str)]) -> Result<()> {
    let class = "RELATION";
    let d = parse(
        x,
        class,
        part,
        "Relationships",
        "http://schemas.openxmlformats.org/package/2006/relationships",
    )?;
    let mut ids = BTreeSet::new();
    for c in &d.children {
        if c.name.text != "Relationship" {
            return Err(no(class, part, c.opening.start, "unknown-entry"));
        }
        let [id, kind, target] = vals(c, ["Id", "Type", "Target"], class, part)?;
        if !ids.insert(id) {
            return Err(no(
                class,
                part,
                c.opening.start,
                "duplicate-relationship-id",
            ));
        }
        if !want.contains(&(id, kind, target)) {
            return Err(no(
                class,
                part,
                c.opening.start,
                "unrecognized-relationship",
            ));
        }
    }
    if ids.len() != want.len() {
        return Err(no(
            class,
            part,
            d.root.opening.start,
            "missing-relationship",
        ));
    }
    Ok(())
}
// These tokens prove table equality only; semantic links have not been checked.
pub(super) struct CheckedPackage(());
pub(super) struct CheckedLinkTables(());
pub(super) fn check_package(types: &[u8], root: &[u8]) -> Result<CheckedPackage> {
    content(types)?;
    relation(root, "_rels/.rels", &ROOT)?;
    Ok(CheckedPackage(()))
}
pub(super) fn check_link_tables(
    _: CheckedPackage,
    diagram: &[u8],
    config: &[u8],
) -> Result<CheckedLinkTables> {
    relation(diagram, "simulink/_rels/blockdiagram.xml.rels", &DIAGRAM)?;
    relation(config, "simulink/_rels/configSetInfo.xml.rels", &CONFIG)?;
    Ok(CheckedLinkTables(()))
}
