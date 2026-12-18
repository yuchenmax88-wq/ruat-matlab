//! Internal carrier proof only. Does not deserialize or project a FIG model.
#![forbid(unsafe_code)]
use std::ops::Range;

const MAX: usize = 1 << 20;
const MAGIC: &[u8] = b"MATLAB 5.0 MAT-file";
const MINI: &[u8] = b"\0\x01IM\0\0\0\0";
const MAT: u16 = 14;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rejected(pub &'static str);
type Result<T> = std::result::Result<T, Rejected>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Envelope {
    /// This is the original slice range of the outer MATLAB graphics model.
    pub graph: Range<usize>,
    /// Original slice range of the primary opaque subsystem MAT matrix.
    pub subsystem: Range<usize>,
    /// A separate slice; this proof does not claim all reachable rows are known.
    pub terminal: Range<usize>,
}

#[derive(Clone, Copy)]
struct Tag<'a> {
    kind: u16,
    at: usize,
    payload_at: usize,
    data: &'a [u8],
}

fn u32_at(s: &[u8], i: usize) -> Result<u32> {
    let end = i.checked_add(4).ok_or(Rejected("offset-limit"))?;
    let data = s.get(i..end).ok_or(Rejected("short-word"))?;
    Ok(u32::from_le_bytes(
        data.try_into().map_err(|_| Rejected("short-word"))?,
    ))
}

fn read<'a>(data: &'a [u8], cursor: &mut usize, p: usize) -> Result<Tag<'a>> {
    let at = *cursor;
    let here = data.get(at..).ok_or(Rejected("tag-position"))?;
    let head = here.get(..8).ok_or(Rejected("short-tag"))?;
    let t = u32_at(head, 0)?;
    let kind = t as u16;
    if !matches!(kind, 1..=7 | 9 | 12..=18) {
        return Err(Rejected("unsupported-tag-type"));
    }
    let compact = (t >> 16) as usize;
    let (base, bytes, step) = if compact == 0 {
        let n = u32_at(head, 4)? as usize;
        let align = n.checked_add(7).ok_or(Rejected("tag-size"))? & !7;
        let end = 8usize.checked_add(align).ok_or(Rejected("tag-size"))?;
        (8, n, end)
    } else {
        if compact > 4 || matches!(kind, 14 | 15) {
            return Err(Rejected("invalid-small-tag"));
        }
        (4, compact, 8)
    };
    let frame = here.get(..step).ok_or(Rejected("tag-outside-parent"))?;
    let after = base + bytes;
    if frame[after..].iter().any(|&b| b != 0) {
        return Err(Rejected("nonzero-padding"));
    }
    *cursor += step;
    Ok(Tag {
        kind,
        at: p + at,
        payload_at: p + at + base,
        data: &frame[base..after],
    })
}

fn exact<'a, const N: usize>(data: &'a [u8], base: usize) -> Result<[Tag<'a>; N]> {
    let mut cursor = 0;
    let mut tags = Vec::with_capacity(N);
    for _ in 0..N {
        tags.push(read(data, &mut cursor, base)?);
    }
    if cursor != data.len() {
        return Err(Rejected("unclassified-tail"));
    }
    tags.try_into().map_err(|_| Rejected("role-count"))
}

fn prefix(mat: Tag<'_>) -> Result<([Tag<'_>; 3], usize)> {
    if mat.kind != MAT {
        return Err(Rejected("expected-matrix"));
    }
    let mut c = 0;
    let f = read(mat.data, &mut c, mat.payload_at)?;
    let dims = read(mat.data, &mut c, mat.payload_at)?;
    let name = read(mat.data, &mut c, mat.payload_at)?;
    if f.kind != 6
        || f.data.len() != 8
        || dims.kind != 5
        || dims.data.len() != 8
        || name.kind != 1
        || name.data.len() > 64
        || u32_at(f.data, 4)? != 0
    {
        return Err(Rejected("matrix-header"));
    }
    Ok(([f, dims, name], c))
}

fn struct_role(mat: Tag<'_>, name: &[u8], count: u32) -> Result<()> {
    let ([f, dims, id], _) = prefix(mat)?;
    if u32_at(f.data, 0)? != 2
        || u32_at(dims.data, 0)? != count
        || u32_at(dims.data, 4)? != count
        || id.data != name
    {
        return Err(Rejected("outer-matrix-role"));
    }
    Ok(())
}

fn byte_row(mat: Tag<'_>) -> Result<Tag<'_>> {
    let ([f, dims, n], at) = prefix(mat)?;
    if u32_at(f.data, 0)? != 9 || u32_at(dims.data, 0)? != 1 || !n.data.is_empty() {
        return Err(Rejected("expected-byte-row"));
    }
    let [r] = exact(&mat.data[at..], mat.payload_at + at)?;
    if r.kind != 2 || r.data.len() != u32_at(dims.data, 4)? as usize {
        return Err(Rejected("byte-row-size"));
    }
    Ok(r)
}

fn terminal_empty(terminal: Tag<'_>) -> Result<()> {
    let r = byte_row(terminal)?;
    let body = r
        .data
        .strip_prefix(MINI)
        .ok_or(Rejected("terminal-mini-header"))?;
    let [mat] = exact(body, r.payload_at + 8)?;
    struct_role(mat, b"", 1)?;
    let (_, at) = prefix(mat)?;
    let [width, key, value] = exact(&mat.data[at..], mat.payload_at + at)?;
    if width.kind != 5
        || width.data != [5, 0, 0, 0]
        || key.kind != 1
        || key.data != b"MCOS\0"
        || value.kind != MAT
        || !value.data.is_empty()
    {
        return Err(Rejected("terminal-mcos-not-empty"));
    }
    Ok(())
}

pub fn profile_envelope(bytes: &[u8]) -> Result<Envelope> {
    if !(128..=MAX).contains(&bytes.len())
        || !bytes.starts_with(MAGIC)
        || bytes[124..128] != [0, 1, b'I', b'M']
    {
        return Err(Rejected("bounded-little-endian-level-five-required"));
    }
    let [legacy, graph, meta, sub] = exact(&bytes[128..], 128)?;
    struct_role(legacy, b"hgS_080000", 0)?;
    struct_role(graph, b"hgM_080000", 1)?;
    struct_role(meta, b"meta_data", 1)?;
    let raw = bytes.get(116..124).ok_or(Rejected("subsystem-pointer"))?;
    let anchor = u64::from_le_bytes(raw.try_into().map_err(|_| Rejected("subsystem-pointer"))?);
    if anchor != sub.at as u64 {
        return Err(Rejected("subsystem-pointer"));
    }
    let r = byte_row(sub)?;
    let body = r
        .data
        .strip_prefix(MINI)
        .ok_or(Rejected("primary-mini-header"))?;
    let [primary, terminal] = exact(body, r.payload_at + 8)?;
    if primary.kind != MAT || primary.data.len() < 32 {
        return Err(Rejected("missing-primary-matrix"));
    }
    terminal_empty(terminal)?;
    Ok(Envelope {
        graph: graph.payload_at..graph.payload_at + graph.data.len(),
        subsystem: primary.payload_at..primary.payload_at + primary.data.len(),
        terminal: terminal.payload_at..terminal.payload_at + terminal.data.len(),
    })
}

pub use wrapper::{CurveView, project_xy};
pub const MAX_INPUT_BYTES: usize = MAX;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncation_size_and_malformed_tags() {
        assert!(profile_envelope(&[]).is_err());
        assert!(profile_envelope(&[0; 128]).is_err());
        assert!(profile_envelope(&vec![0; MAX + 1]).is_err());
        let mut pos = 0;
        assert!(read(&[14, 0, 0, 0, 255, 255, 255, 255], &mut pos, 0).is_err());
        assert!(read(&[1, 0, 5, 0, 0, 0, 0, 0], &mut pos, 0).is_err());
        assert!(read(&[1, 0, 1, 0, 0, 0, 0, 1], &mut pos, 0).is_err());
    }
    #[test]
    #[ignore = "separately authenticated private producer witnesses"]
    fn real_envelopes_are_not_the_import_gate() {
        for env in ["RUAT_FIG_A", "RUAT_FIG_B"] {
            let path = std::env::var_os(env).expect("set verified witness path");
            let mut bytes = std::fs::read(path).unwrap();
            let e = profile_envelope(&bytes).unwrap();
            assert!(e.graph.end < e.subsystem.start && e.subsystem.end < e.terminal.start);
            let anchor = bytes[116];
            bytes[116] ^= 8;
            assert_eq!(profile_envelope(&bytes), Err(Rejected("subsystem-pointer")));
            bytes[116] = anchor;
            bytes.push(0);
            assert_eq!(profile_envelope(&bytes), Err(Rejected("unclassified-tail")));
            bytes.pop();
            let end = e.terminal.end;
            bytes[end - 4] = 8;
            assert!(profile_envelope(&bytes).is_err());
        }
    }
}

mod wrapper;

/// Draft gate only: test FileWrapper framing and reject serialized callbacks.
/// Returning success conveys no authority to project or import a FIG.
pub fn preflight_wrapper(bytes: &[u8]) -> Result<()> {
    wrapper::preflight(bytes)
}
