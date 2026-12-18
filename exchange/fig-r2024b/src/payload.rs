use super::*;
enum Guard {
    None,
    Finite,
    NegativeInfinity,
    ThemeAuto,
    False,
}
enum Shape {
    Vector,
    Primitive(u32, [usize; 2], u16, usize, Guard),
    Cell([usize; 2], &'static [Shape]),
    Struct(&'static [(&'static str, Shape)]),
}
include!("payload_profile.rs");
fn floats(raw: &[u8], neg: bool) -> bool {
    raw.len().is_multiple_of(8)
        && raw.as_chunks::<8>().0.iter().all(|x| {
            let v = u64::from_le_bytes(*x);
            if neg {
                v == f64::NEG_INFINITY.to_bits()
            } else {
                f64::from_bits(v).is_finite()
            }
        })
}
pub(super) fn fields<'a>(tag: Tag<'a>, name: &[u8], keys: &[&str]) -> Result<Vec<Tag<'a>>> {
    let (flags, dims, id, at) = matrix(tag)?;
    if flags != 2 || dims != [1, 1] || name != id {
        return Err(no("scalar-struct"));
    }
    let v = parts(&tag.data[at..], tag.payload_at + at, 2 + keys.len())?;
    if v.len() != 2 + keys.len() || v[0].kind != 5 || v[0].data.len() != 4 || v[1].kind != 1 {
        return Err(no("struct-fields"));
    }
    let width = u32_at(v[0].data, 0)? as usize;
    if !(1..=128).contains(&width)
        || v[1].data.len() != width * keys.len()
        || v[2..].iter().any(|c| c.kind != MAT)
    {
        return Err(no("struct-fields"));
    }
    for (slot, key) in v[1].data.chunks_exact(width).zip(keys) {
        let k = key.as_bytes();
        if k.len() >= width || !slot.starts_with(k) || !zero(&slot[k.len()..]) {
            return Err(no("struct-field-name"));
        }
    }
    Ok(v[2..].to_vec())
}
fn check(tag: Tag<'_>, s: &Shape) -> Result<Option<usize>> {
    let (f, d, id, at) = matrix(tag)?;
    if !id.is_empty() {
        return Err(no("named-payload"));
    }
    let rest = &tag.data[at..];
    let base = tag.payload_at + at;
    match s {
        Shape::Vector => {
            let [p] = exact(rest, base)?;
            if f != 6
                || d[0] != 1
                || !(1..=4096).contains(&d[1])
                || p.kind != 9
                || p.data.len() != d[1] * 8
                || !floats(p.data, false)
            {
                return Err(no("coordinate-domain"));
            }
            return Ok(Some(d[1]));
        }
        Shape::Primitive(flags, dims, dt, n, g) => {
            let [p] = exact(rest, base)?;
            if f != *flags || d != *dims || p.kind != *dt || p.data.len() != *n {
                return Err(no("payload-shape"));
            }
            let ok = match g {
                Guard::None => true,
                Guard::Finite => floats(p.data, false),
                Guard::NegativeInfinity => floats(p.data, true),
                Guard::False => p.data == [0],
                Guard::ThemeAuto => p.data == [97, 0, 117, 0, 116, 0, 111, 0],
            };
            if !ok {
                return Err(no("payload-value"));
            }
        }
        Shape::Cell(dims, children) => {
            if f != 1 || d != *dims {
                return Err(no("cell-shape"));
            }
            let items = parts(rest, base, children.len())?;
            if items.len() != children.len() {
                return Err(no("cell-count"));
            }
            for (item, child) in items.into_iter().zip(*children) {
                check(item, child)?;
            }
        }
        Shape::Struct(records) => {
            let keys: Vec<_> = records.iter().map(|x| x.0).collect();
            for (item, row) in fields(tag, b"", &keys)?.into_iter().zip(*records) {
                check(item, &row.1)?;
            }
        }
    };
    Ok(None)
}
pub(super) fn verify(tag: Tag<'_>, i: u8) -> Result<Option<usize>> {
    check(tag, &spec(i).ok_or(no("unknown-payload-rule"))?)
}
