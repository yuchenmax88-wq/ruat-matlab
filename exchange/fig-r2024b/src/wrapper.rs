#[path = "graph.rs"]
mod graph;
#[path = "metadata.rs"]
mod metadata;
#[path = "payload.rs"]
mod payload;
use super::{MAT, Rejected, Result, Tag, exact, prefix, profile_envelope, read, u32_at};
use std::collections::BTreeSet;

fn no(code: &'static str) -> Rejected {
    Rejected(code)
}

fn parts<'a>(data: &'a [u8], base: usize, max: usize) -> Result<Vec<Tag<'a>>> {
    let mut c = 0;
    let mut out = Vec::new();
    while c < data.len() {
        if out.len() == max {
            return Err(no("element-budget"));
        }
        out.push(read(data, &mut c, base)?);
    }
    Ok(out)
}

fn matrix(tag: Tag<'_>) -> Result<(u32, [usize; 2], &[u8], usize)> {
    let ([f, d, n], at) = prefix(tag)?;
    let a = u32_at(d.data, 0)? as usize;
    let b = u32_at(d.data, 4)? as usize;
    if a > super::MAX || b > super::MAX {
        return Err(no("matrix-dimensions"));
    }
    Ok((u32_at(f.data, 0)?, [a, b], n.data, at))
}

fn single_field<'a>(tag: Tag<'a>, name: &[u8], key: &[u8]) -> Result<Tag<'a>> {
    let (flags, dims, n, at) = matrix(tag)?;
    let [w, k, v] = exact(&tag.data[at..], tag.payload_at + at)?;
    if flags != 2
        || dims != [1, 1]
        || n != name
        || w.kind != 5
        || w.data.len() != 4
        || u32_at(w.data, 0)? as usize != key.len() + 1
        || k.kind != 1
        || k.data.strip_suffix(&[0]) != Some(key)
        || v.kind != MAT
    {
        return Err(no("unexpected-struct-field"));
    }
    Ok(v)
}

fn opaque<'a>(tag: Tag<'a>, label: &[u8]) -> Result<Tag<'a>> {
    let [f, n, mechanism, class, value] = exact(tag.data, tag.payload_at)?;
    if tag.kind != MAT
        || f.kind != 6
        || f.data != [17, 0, 0, 0, 0, 0, 0, 0]
        || [n.kind, mechanism.kind, class.kind] != [1, 1, 1]
        || !n.data.is_empty()
        || mechanism.data != b"MCOS"
        || class.data != label
        || value.kind != MAT
    {
        return Err(no("unexpected-opaque-wrapper"));
    }
    Ok(value)
}

fn column(tag: Tag<'_>, flags: u32, limit: usize) -> Result<(usize, usize)> {
    let (f, [rows, cols], name, at) = matrix(tag)?;
    if f != flags || cols != 1 || rows > limit || !name.is_empty() {
        return Err(no("unexpected-column"));
    }
    Ok((rows, at))
}

fn zero(data: &[u8]) -> bool {
    data.iter().all(|&b| b == 0)
}

fn is_callback(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.contains("fcn") || lower.contains("callback"))
        && !matches!(
            name,
            "CreateFcnMode" | "DeleteFcnMode" | "CloseRequestFcnMode" | "ButtonDownFcnMode"
        )
}

fn names(link: &[u8], n: usize, stop: usize) -> Result<Vec<&str>> {
    let mut region = &link[40..stop];
    let mut out = vec![""];
    for _ in 0..n {
        let end = region
            .iter()
            .position(|&b| b == 0)
            .ok_or(no("string-terminator"))?;
        let s = &region[..end];
        if s.is_empty() || s.len() > 128 || !s.iter().all(|&b| (32..=126).contains(&b)) {
            return Err(no("string-character"));
        }
        out.push(std::str::from_utf8(s).map_err(|_| no("string-character"))?);
        region = &region[end + 1..];
    }
    if !zero(region) || region.len() >= 8 {
        return Err(no("string-padding"));
    }
    Ok(out)
}

fn rows<const WIDTH: usize>(region: &[u8], cap: usize) -> Result<Vec<[usize; WIDTH]>> {
    let stride = WIDTH * 4;
    if !region.len().is_multiple_of(stride) || region.len() / stride > cap {
        return Err(no("row-bound"));
    }
    region
        .chunks_exact(stride)
        .map(|r| {
            let mut row = [0; WIDTH];
            for (i, w) in row.iter_mut().enumerate() {
                *w = u32_at(r, 4 * i)? as usize;
            }
            Ok(row)
        })
        .collect()
}

fn link_preflight<'a>(
    link: &'a [u8],
    cells: &[Tag<'a>],
    root: (usize, usize),
    meta: Tag<'a>,
    tail: &[Tag<'a>],
) -> Result<CurveView<'a>> {
    let slots = cells.len();
    if !(40..=65536).contains(&link.len()) || u32_at(link, 0)? != 4 {
        return Err(no("link-header"));
    }
    let n = u32_at(link, 4)? as usize;
    let mut r = [40; 9];
    for (i, bound) in r[1..].iter_mut().enumerate() {
        *bound = u32_at(link, 8 + 4 * i)? as usize;
    }
    if !(1..=512).contains(&n)
        || r[8] != link.len()
        || r.windows(2).any(|p| p[0] > p[1] || p[1] % 8 != 0)
    {
        return Err(no("link-boundaries"));
    }
    let strings = names(link, n, r[1])?;
    let classes = rows::<4>(&link[r[1]..r[2]], 256)?;
    if classes.len() < 2
        || classes[0] != [0; 4]
        || classes[1..]
            .iter()
            .any(|&[pkg, cls, c, d]| pkg > n || !(1..=n).contains(&cls) || c != 0 || d != 0)
    {
        return Err(no("class-table"));
    }
    let objects = rows::<6>(&link[r[3]..r[4]], 512)?;
    if objects.len() < 2
        || objects[0] != [0; 6]
        || objects[1..]
            .iter()
            .any(|&[cls, b, c, _, _, _]| cls == 0 || cls >= classes.len() || b != 0 || c != 0)
    {
        return Err(no("object-table"));
    }
    let dynamic = &link[r[5]..r[6]];
    if !zero(dynamic)
        || !(1..=513).contains(&(dynamic.len() / 8))
        || r[7] != r[6]
        || link[r[7]..r[8]] != [0; 8]
    {
        return Err(no("unexpected-link-trailer"));
    }

    let saved = &link[r[2]..r[3]];
    let normal = &link[r[4]..r[5]];
    let saved = sets(saved, true, &strings, slots)?;
    let normal = sets(normal, false, &strings, slots)?;
    ownership(&objects, &saved, &normal, slots)?;
    let mut dyn_owned = vec![false; dynamic.len() / 8 - 1];
    for &[_, _, _, saved_id, normal_id, dyn_id] in &objects[1..] {
        match (saved_id, normal_id, dyn_id) {
            (0, n, k) if n != 0 && k != 0 => claim(&mut dyn_owned, k - 1, "dynamic-record-owner")?,
            (s, 0, 0) if s != 0 => (),
            _ => return Err(no("dynamic-record-reference")),
        }
    }
    if dyn_owned.iter().any(|owned| !owned) {
        return Err(no("unclaimed-dynamic-record"));
    }

    let context = graph::Context {
        strings: &strings,
        classes: &classes,
        objects: &objects,
        normal: &normal,
        cells,
    };
    let roles = graph::role_ids(&context, root)?;
    metadata::validate(&context, &saved, &roles, meta)?;
    metadata::pools(&context, &saved, tail, graph::ALLOWED_CLASSES)?;
    curve_after_closure(&context, &roles)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ValueRef<'a> {
    Symbol(&'a str),
    Slot(usize),
    Immediate(u32),
}
#[derive(Debug, Eq, PartialEq)]
struct Prop<'a> {
    key: &'a str,
    value: ValueRef<'a>,
}
type SetTable<'a> = Vec<Vec<Prop<'a>>>;

fn sets<'a>(data: &[u8], saved: bool, strings: &[&'a str], slots: usize) -> Result<SetTable<'a>> {
    if data.get(..8) != Some(&[0; 8]) {
        return Err(no("property-table-prefix"));
    }
    let mut pos = 8;
    let mut sets = Vec::new();
    while pos < data.len() {
        let n = u32_at(data, pos)? as usize;
        if n > 256 || sets.len() == 512 {
            return Err(no("property-row-budget"));
        }
        let end = pos + 4 + n * 12;
        let padded = (end + 7) & !7;
        let entries = data.get(pos + 4..end).ok_or(no("short-property-table"))?;
        if !zero(data.get(end..padded).ok_or(no("short-property-padding"))?) {
            return Err(no("property-padding"));
        }
        let mut props = Vec::with_capacity(n);
        let mut keys = BTreeSet::new();
        for f in entries.as_chunks::<12>().0 {
            let k = u32_at(f, 0)? as usize;
            let raw_tag = u32_at(f, 4)?;
            let raw = u32_at(f, 8)?;
            let id = raw as usize;
            let key = strings
                .get(k)
                .copied()
                .filter(|_| k != 0)
                .ok_or(no("invalid-property-name"))?;
            if !keys.insert(key) {
                return Err(no("invalid-property-name"));
            }
            if is_callback(key) {
                return Err(no("serialized-callback"));
            }
            if saved && (n != 1 || key != "any" || raw_tag != 1) {
                return Err(no("invalid-property-value-reference"));
            }
            let value = match raw_tag {
                0 if id > 0 && id < strings.len() => ValueRef::Symbol(strings[id]),
                1 if id < slots => ValueRef::Slot(id),
                2 => ValueRef::Immediate(raw),
                _ => return Err(no("invalid-property-value-reference")),
            };
            props.push(Prop { key, value });
        }
        sets.push(props);
        pos = padded;
    }
    Ok(sets)
}

fn claim(owners: &mut [bool], index: usize, err: &'static str) -> Result<()> {
    let slot = owners.get_mut(index).ok_or(no(err))?;
    if std::mem::replace(slot, true) {
        return Err(no(err));
    }
    Ok(())
}

fn ownership(
    objects: &[[usize; 6]],
    saved: &SetTable<'_>,
    normal: &SetTable<'_>,
    slots: usize,
) -> Result<()> {
    let mut saved_owned = vec![false; saved.len()];
    let mut normal_owned = vec![false; normal.len()];
    let mut vals = vec![false; slots];
    for &[_, _, _, s, n, _] in objects.iter().skip(1) {
        let set = match (s, n) {
            (s, 0) if s > 0 => {
                claim(&mut saved_owned, s - 1, "saved-set-owner")?;
                &saved[s - 1]
            }
            (0, n) if n > 0 => {
                claim(&mut normal_owned, n - 1, "normal-set-owner")?;
                &normal[n - 1]
            }
            _ => return Err(no("property-set-reference")),
        };
        for p in set {
            if let ValueRef::Slot(i) = p.value {
                claim(&mut vals, i, "property-slot-owner")?;
            }
        }
    }
    if saved_owned
        .iter()
        .chain(&normal_owned)
        .chain(&vals)
        .any(|&x| !x)
    {
        return Err(no("unclaimed-set-or-slot"));
    }
    Ok(())
}

pub fn project_xy(bytes: &[u8]) -> Result<CurveView<'_>> {
    let e = profile_envelope(bytes)?;
    // These offsets were obtained from validated tagged ranges, not fixture locations.
    let make_matrix = |range: std::ops::Range<usize>| Tag {
        kind: MAT,
        at: range.start - 8,
        payload_at: range.start,
        data: &bytes[range],
    };
    let root = single_field(make_matrix(e.graph), b"hgM_080000", b"GraphicsObjects")?;
    let root_ref = opaque(root, b"matlab.graphics.internal.figfile.GraphicsObjects")?;
    let (n, at) = column(root_ref, 13, 6)?;
    let [reference] = exact(&root_ref.data[at..], root_ref.payload_at + at)?;
    if n != 6
        || reference.kind != 6
        || reference.data.len() != 24
        || reference.data[..16] != [0, 0, 0, 221, 2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]
    {
        return Err(no("root-reference"));
    }
    let primary = single_field(make_matrix(e.subsystem), b"", b"MCOS")?;
    let wrapper = opaque(primary, b"FileWrapper__")?;
    let (n, at) = column(wrapper, 1, 1024)?;
    let pool = parts(&wrapper.data[at..], wrapper.payload_at + at, n)?;
    if n < 6 || pool.len() != n || pool.iter().any(|t| t.kind != MAT) || !pool[1].data.is_empty() {
        return Err(no("wrapper-cells"));
    }
    let first = pool[0];
    let (size, at) = column(first, 9, 65536)?;
    let [link] = exact(&first.data[at..], first.payload_at + at)?;
    if link.kind != 2 || link.data.len() != size {
        return Err(no("wrapper-link-vector"));
    }
    let [legacy, _, meta, _] = exact(&bytes[128..], 128)?;
    let (_, at) = prefix(legacy)?;
    let [width, names] = exact(&legacy.data[at..], legacy.payload_at + at)?;
    if width.kind != 5 || width.data != [11, 0, 0, 0] || names.kind != 1 || names.data.len() != 55 {
        return Err(no("legacy-field-framing"));
    }
    for (slot, name) in names.data.as_chunks::<11>().0.iter().zip([
        "type",
        "handle",
        "properties",
        "children",
        "special",
    ]) {
        if !slot.starts_with(name.as_bytes()) || !zero(&slot[name.len()..]) {
            return Err(no("legacy-field-layout"));
        }
    }
    link_preflight(
        link.data,
        &pool[2..n - 3],
        graph::descriptor(root_ref, false)?,
        meta,
        &pool[n - 3..],
    )
}

pub(super) fn preflight(bytes: &[u8]) -> Result<()> {
    project_xy(bytes).map(|_| ())
}
/// Verified ordered X/Y words from one supported, passive FIG line.
pub struct CurveView<'a> {
    x: Tag<'a>,
    y: Tag<'a>,
}
impl CurveView<'_> {
    pub fn pairs(&self) -> impl ExactSizeIterator<Item = (u64, u64)> + '_ {
        self.x
            .data
            .as_chunks::<8>()
            .0
            .iter()
            .zip(self.y.data.as_chunks::<8>().0)
            .map(|(x, y)| (u64::from_le_bytes(*x), u64::from_le_bytes(*y)))
    }
    pub fn source_spans(&self) -> [std::ops::Range<usize>; 2] {
        [self.x, self.y].map(|t| t.payload_at..t.payload_at + t.data.len())
    }
}
fn curve_after_closure<'a>(
    ctx: &graph::Context<'a, '_>,
    roles: &std::collections::BTreeMap<&str, usize>,
) -> Result<CurveView<'a>> {
    let oid = *roles.get("line").ok_or(no("projection-line"))?;
    let row = ctx.objects.get(oid).ok_or(no("projection-line"))?;
    let props = ctx
        .normal
        .get(row[4].checked_sub(1).ok_or(no("projection-set"))?)
        .ok_or(no("projection-set"))?;
    let axis = |key: &str| -> Result<Tag<'a>> {
        let p = props
            .iter()
            .find(|p| p.key == key)
            .ok_or(no("projection-axis"))?;
        let ValueRef::Slot(i) = p.value else {
            return Err(no("projection-slot"));
        };
        let t = *ctx.cells.get(i).ok_or(no("projection-slot"))?;
        let (f, d, id, at) = matrix(t)?;
        let [raw] = exact(&t.data[at..], t.payload_at + at)?;
        if f != 6
            || !id.is_empty()
            || d[0] != 1
            || !(1..=4096).contains(&d[1])
            || raw.kind != 9
            || raw.data.len() != d[1] * 8
        {
            return Err(no("projection-row"));
        }
        Ok(raw)
    };
    let x = axis("XData_I")?;
    let y = axis("YData_I")?;
    if x.data.len() != y.data.len() {
        return Err(no("projection-width"));
    }
    Ok(CurveView { x, y })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialized_callback_has_no_value_or_projection_path() {
        // A normal set with one callback key and arbitrary invalid value pointer.
        let words = [0_u32, 0, 1, 1, 1, u32::MAX];
        let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        assert_eq!(
            sets(&bytes, false, &["", "CloseRequestFcn_IS"], 1),
            Err(no("serialized-callback"))
        );
        assert!(sets(&bytes, false, &["", "CloseRequestFcnMode"], 1).is_err());
    }

    #[test]
    fn owners_are_permutation_not_count() {
        let obj = [[0; 6], [1, 0, 0, 1, 0, 0], [2, 0, 0, 0, 1, 1]];
        let saved = vec![vec![Prop {
            key: "any",
            value: ValueRef::Slot(1),
        }]];
        let normal = vec![vec![Prop {
            key: "K",
            value: ValueRef::Slot(0),
        }]];
        assert_eq!(ownership(&obj, &saved, &normal, 2), Ok(()));
        assert_eq!(
            ownership(&obj, &saved, &normal, 3),
            Err(no("unclaimed-set-or-slot"))
        );
        let dup = vec![vec![Prop {
            key: "K",
            value: ValueRef::Slot(1),
        }]];
        assert_eq!(
            ownership(&obj, &saved, &dup, 2),
            Err(no("property-slot-owner"))
        );
        assert_eq!(
            ownership(&[obj[0], obj[1], obj[1]], &saved, &normal, 2),
            Err(no("saved-set-owner"))
        );
    }

    #[test]
    #[ignore = "separately authenticated private MATLAB witnesses"]
    fn real_wrapper_and_callback() {
        let a = std::fs::read(std::env::var_os("RUAT_FIG_A").unwrap()).unwrap();
        let b = std::fs::read(std::env::var_os("RUAT_FIG_B").unwrap()).unwrap();
        assert_eq!(preflight(&a), Ok(()));
        assert_eq!(preflight(&b), Err(no("serialized-callback")));
        // Independent witness supplied row spans; production parser never uses these offsets.
        let mut alias = a.clone();
        let x = alias[8092..8096].to_vec();
        alias[8116..8120].copy_from_slice(&x);
        assert_eq!(preflight(&alias), Err(no("property-slot-owner")));
        // These are fixture-only offsets from a separate reader.
        for (offset, bytes, reason) in [
            (23456, &a[21288..21292], "role-identity"),
            (28248, b"x".as_slice(), "payload-value"),
            (27060, &[1], "payload-value"),
            (30368, &[1], "alias-pool"),
            (1068, &[1], "unsupported-release-update"),
            (28720, b"g".as_slice(), "unsupported-release-metadata"),
            (17104, &f64::NAN.to_le_bytes(), "coordinate-domain"),
        ] {
            let mut changed = a.clone();
            changed[offset..offset + bytes.len()].copy_from_slice(bytes);
            assert_eq!(preflight(&changed), Err(no(reason)), "at {offset}");
        }
        // Refuse malformed file pointers without opening any object.
        let mut edited = a;
        edited[116..124].fill(0);
        assert_eq!(preflight(&edited), Err(no("subsystem-pointer")));
    }
}
