use super::graph::Context;
use super::*;
use std::collections::BTreeMap;
fn ascii_string(tag: Tag<'_>, count: usize) -> Result<Vec<u8>> {
    let (_, _, _, at) = matrix(tag)?;
    let [v] = exact(&tag.data[at..], tag.payload_at + at)?;
    let need = 40 + count * 2;
    if v.kind != 13 || v.data.len() != need.next_multiple_of(8) || !zero(&v.data[need..]) {
        return Err(no("metadata-string-framing"));
    }
    for (word, want) in v.data[..40]
        .as_chunks::<8>()
        .0
        .iter()
        .zip([1u64, 2, 1, 1, count as u64])
    {
        if u64::from_le_bytes(*word) != want {
            return Err(no("metadata-string-header"));
        }
    }
    v.data[40..need]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[v, hi]| {
            if hi == 0 && v.is_ascii() {
                Ok(v)
            } else {
                Err(no("metadata-string-encoding"))
            }
        })
        .collect()
}
pub(super) fn validate<'a>(
    ctx: &Context<'a, '_>,
    saved: &SetTable<'a>,
    roles: &BTreeMap<&str, usize>,
    meta: Tag<'a>,
) -> Result<()> {
    let fields = payload::fields(meta, b"meta_data", &["matlab_release", "uuid"])?;
    let release = payload::fields(fields[0], b"", &["Release", "Stage", "Update", "Date"])?;
    let update = release[2];
    let (f, d, id, at) = matrix(update)?;
    let [v] = exact(&update.data[at..], update.payload_at + at)?;
    if f != 6 || d != [1, 1] || !id.is_empty() || v.kind != 2 || v.data != [0] {
        return Err(no("unsupported-release-update"));
    }
    let mut owned: BTreeSet<_> = roles.values().copied().collect();
    for (j, wrapped) in [release[0], release[1], release[3], fields[1]]
        .into_iter()
        .enumerate()
    {
        let (class, ti) = if j == 2 {
            ("datetime", 17)
        } else if j == 3 {
            ("string", 67)
        } else {
            ("string", 66)
        };
        let desc = opaque(wrapped, class.as_bytes())?;
        let (oid, cid) = graph::descriptor(desc, false)?;
        let row = ctx.objects.get(oid).ok_or(no("metadata-object"))?;
        if oid == 0 || !owned.insert(oid) || row[0] != cid || !ctx.class_is(cid, class) {
            return Err(no("metadata-object-identity"));
        }
        let (key, set) = if j == 2 && row[3] == 0 && row[4] > 0 {
            ("data", ctx.normal.get(row[4] - 1))
        } else if j != 2 && row[3] > 0 && row[4] == 0 {
            ("any", saved.get(row[3] - 1))
        } else {
            return Err(no("metadata-set"));
        };
        let Some(
            [
                Prop {
                    key: actual,
                    value: ValueRef::Slot(i),
                },
            ],
        ) = set.map(Vec::as_slice)
        else {
            return Err(no("metadata-rows"));
        };
        if *actual != key {
            return Err(no("metadata-property"));
        }
        let cell = *ctx.cells.get(*i).ok_or(no("metadata-slot"))?;
        payload::verify(cell, ti)?;
        let ok = match j {
            0 => ascii_string(cell, 6)? == b"R2024b",
            1 => ascii_string(cell, 7)? == b"release",
            2 => true,
            _ => ascii_string(cell, 36)?.iter().enumerate().all(|(k, &v)| {
                if [8, 13, 18, 23].contains(&k) {
                    v == b'-'
                } else {
                    v.is_ascii_digit() || (b'a'..=b'f').contains(&v)
                }
            }),
        };
        if !ok {
            return Err(no("unsupported-release-metadata"));
        }
    }
    if owned.len() + 1 != ctx.objects.len() {
        return Err(no("unclaimed-object"));
    }
    Ok(())
}
fn empty_class_row(t: Tag<'_>) -> Result<()> {
    let (f, d, id, at) = matrix(t)?;
    let [w, k] = exact(&t.data[at..], t.payload_at + at)?;
    if f != 2
        || d != [1, 0]
        || !id.is_empty()
        || w.kind != 5
        || w.data != [1, 0, 0, 0]
        || k.kind != 1
        || !k.data.is_empty()
    {
        return Err(no("class-default-nonempty"));
    }
    Ok(())
}
pub(super) fn pools(
    ctx: &Context<'_, '_>,
    saved: &SetTable<'_>,
    tail: &[Tag<'_>],
    class_names: &[&str],
) -> Result<()> {
    let [shared, alias, defaults] = tail else {
        return Err(no("pool-count"));
    };
    let size = ctx.classes.len();
    if size != 1 + class_names.len()
        || class_names
            .iter()
            .any(|q| (1..size).filter(|&i| ctx.class_is(i, q)).count() != 1)
    {
        return Err(no("class-coverage"));
    }
    for (pool, with_defaults) in [(*shared, false), (*defaults, true)] {
        let (n, at) = column(pool, 1, 256)?;
        let vals = parts(&pool.data[at..], pool.payload_at + at, n)?;
        if n != size || vals.len() != n {
            return Err(no("per-class-pool"));
        }
        for (i, v) in vals.into_iter().enumerate() {
            if with_defaults && ctx.class_is(i, "datetime") {
                payload::verify(v, 68)?;
            } else {
                empty_class_row(v)?;
            }
        }
    }
    let (n, at) = column(*alias, 12, 256)?;
    let [q] = exact(&alias.data[at..], alias.payload_at + at)?;
    if n != size || q.kind != 5 || q.data.len() != 4 * n || !zero(q.data) {
        return Err(no("alias-pool"));
    }
    let mut used = BTreeSet::from(["fmt", "tz"]);
    for &[p, c, _, _] in &ctx.classes[1..] {
        if p != 0 {
            used.insert(ctx.strings[p]);
        }
        used.insert(ctx.strings[c]);
    }
    for prop in saved.iter().chain(ctx.normal).flatten() {
        used.insert(prop.key);
        if let ValueRef::Symbol(s) = prop.value {
            used.insert(s);
        }
    }
    if used.len() != ctx.strings.len() - 1
        || ctx.strings[1..].iter().copied().collect::<BTreeSet<_>>() != used
    {
        return Err(no("string-coverage"));
    }
    Ok(())
}
