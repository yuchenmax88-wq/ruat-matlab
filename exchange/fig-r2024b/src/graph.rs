use super::*;
use std::collections::{BTreeMap, VecDeque};
enum Rule {
    Symbol(&'static str),
    Immediate(u32),
    Reference(&'static str, bool),
    Payload,
    Unsupported,
}
include!("graph_profile.rs");
pub(super) fn descriptor(tag: Tag<'_>, empty: bool) -> Result<(usize, usize)> {
    let (n, at) = column(tag, 13, 6)?;
    let [raw] = exact(&tag.data[at..], tag.payload_at + at)?;
    if n != if empty { 5 } else { 6 }
        || raw.kind != 6
        || raw.data.len() != n * 4
        || u32_at(raw.data, 0)? != 0xdd000000
        || u32_at(raw.data, 4)? != 2
        || u32_at(raw.data, 8)? != u32::from(!empty)
        || u32_at(raw.data, 12)? != u32::from(!empty)
    {
        return Err(no("object-descriptor"));
    }
    if empty {
        Ok((0, u32_at(raw.data, 16)? as usize))
    } else {
        Ok((
            u32_at(raw.data, 16)? as usize,
            u32_at(raw.data, 20)? as usize,
        ))
    }
}
pub(super) struct Context<'a, 'b> {
    pub(super) strings: &'b [&'a str],
    pub(super) classes: &'b [[usize; 4]],
    pub(super) objects: &'b [[usize; 6]],
    pub(super) normal: &'b SetTable<'a>,
    pub(super) cells: &'b [Tag<'a>],
}
impl Context<'_, '_> {
    pub(super) fn class_is(&self, id: usize, name: &str) -> bool {
        let Some(&[p, c, 0, 0]) = self.classes.get(id) else {
            return false;
        };
        let (pkg, cls) = name.rsplit_once('.').unwrap_or(("", name));
        id != 0 && self.strings.get(p) == Some(&pkg) && self.strings.get(c) == Some(&cls)
    }
}
pub(super) fn role_ids(
    ctx: &Context<'_, '_>,
    root: (usize, usize),
) -> Result<BTreeMap<&'static str, usize>> {
    let mut roles = BTreeMap::new();
    let mut owners = BTreeSet::new();
    let mut todo = VecDeque::from([("container", root)]);
    let mut aliases = Vec::new();
    let mut widths = [None; 2];
    while let Some((role, (oid, cid))) = todo.pop_front() {
        let spec = decl(role).ok_or(no("unknown-role"))?;
        let row = ctx.objects.get(oid).ok_or(no("object-id"))?;
        if oid == 0
            || row[0] != cid
            || !ctx.class_is(cid, spec.class)
            || row[3] != 0
            || row[4] == 0
            || !owners.insert(oid)
            || roles.insert(role, oid).is_some()
        {
            return Err(no("role-identity"));
        }
        let props = ctx.normal.get(row[4] - 1).ok_or(no("role-set"))?;
        if props.len() != spec.rows.len() {
            return Err(no("role-keys"));
        }
        for p in props {
            let i = spec
                .rows
                .binary_search_by_key(&p.key, |row| row.0)
                .map_err(|_| no("role-keys"))?;
            match (prop_rule(spec.rows[i].1), &p.value) {
                (Rule::Symbol(want), ValueRef::Symbol(got)) if want == *got => (),
                (Rule::Immediate(want), ValueRef::Immediate(got)) if want == *got => (),
                (Rule::Payload, ValueRef::Slot(slot)) if *slot < ctx.cells.len() => {
                    if let Some(width) = payload::verify(ctx.cells[*slot], spec.rows[i].1)? {
                        let axis = match (role, p.key) {
                            ("line", "XData_I") => 0,
                            ("line", "YData_I") => 1,
                            _ => return Err(no("unexpected-coordinate-role")),
                        };
                        if widths[axis].replace(width).is_some() {
                            return Err(no("coordinate-role-duplicate"));
                        }
                    }
                }
                (Rule::Reference(class, empty), ValueRef::Slot(i)) => {
                    let v = descriptor(*ctx.cells.get(*i).ok_or(no("slot-index"))?, empty)?;
                    if !ctx.class_is(v.1, class) {
                        return Err(no("reference-class"));
                    }
                    match (empty, target(role, p.key)) {
                        (true, None) => (),
                        (false, Some(child))
                            if v.0 != 0
                                && ctx.objects.get(v.0).is_some_and(|row| row[0] == v.1) =>
                        {
                            if role == "clip" && child == "line" {
                                aliases.push((child, v.0))
                            } else {
                                todo.push_back((child, v))
                            }
                        }
                        _ => return Err(no("reference-cardinality")),
                    }
                }
                _ => return Err(no("role-property-type")),
            }
        }
    }
    if roles.len() != 21
        || aliases.len() != 1
        || aliases.iter().any(|(k, i)| roles.get(k) != Some(i))
    {
        return Err(no("role-closure"));
    }
    if widths[0].is_none() || widths[0] != widths[1] {
        return Err(no("coordinate-lengths"));
    }
    Ok(roles)
}
