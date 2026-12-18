//! P0 Level 5 MAT data: uncompressed finite real dense binary64 only.
//! This codec performs no filesystem access or workspace execution.
use crate::{Matrix, Result, Workspace, identifier, limits};
use std::collections::BTreeSet;

pub const FILE_LIMIT: usize = 2 * 1024 * 1024;
pub const VERSION: u16 = 0x0100;
const HEADER: usize = 128;
const DESCRIPTION: usize = 116;
const MAGIC: &[u8] = b"MATLAB 5.0 MAT-file";
const CANONICAL_DESCRIPTION: &[u8] = b"MATLAB 5.0 MAT-file, RUAT finite real dense binary64";
const MAX_NAME: usize = 48;
const MAX_VARS: usize = 128;
const TAG_BYTES: usize = 8;
const MI_INT8: u16 = 1;
const MI_INT32: u16 = 5;
const MI_UINT32: u16 = 6;
const MI_DOUBLE: u16 = 9;
const MI_MATRIX: u16 = 14;
const MI_COMPRESSED: u16 = 15;
const MX_DOUBLE_CLASS: u32 = 6;
const KEYWORDS: [&str; 20] = [
    "break",
    "case",
    "catch",
    "classdef",
    "continue",
    "else",
    "elseif",
    "end",
    "for",
    "function",
    "global",
    "if",
    "otherwise",
    "parfor",
    "persistent",
    "return",
    "spmd",
    "switch",
    "try",
    "while",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}

impl Endian {
    pub fn label(self) -> &'static str {
        match self {
            Self::Little => "little",
            Self::Big => "big",
        }
    }

    fn u16(self, b: [u8; 2]) -> u16 {
        match self {
            Self::Little => u16::from_le_bytes(b),
            Self::Big => u16::from_be_bytes(b),
        }
    }

    fn u32(self, b: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(b),
            Self::Big => u32::from_be_bytes(b),
        }
    }

    fn f64(self, b: [u8; 8]) -> f64 {
        f64::from_bits(match self {
            Self::Little => u64::from_le_bytes(b),
            Self::Big => u64::from_be_bytes(b),
        })
    }
}

#[derive(Debug)]
pub struct Variable {
    pub name: String,
    pub rows: usize,
    pub cols: usize,
    pub byte_offset: usize,
}

#[derive(Debug)]
pub struct Mat5 {
    pub source_endian: Endian,
    pub bytes: usize,
    pub components: usize,
    pub variables: Vec<Variable>,
    workspace: Workspace,
}

#[derive(Debug)]
pub struct Selection {
    pub selected: Vec<String>,
    pub excluded: Vec<String>,
}

#[derive(Debug)]
pub struct Imported {
    pub workspace: Workspace,
    pub selection: Selection,
}

#[derive(Debug)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub selection: Selection,
    pub history_entries_omitted: usize,
}

fn at(code: &str, offset: usize, detail: &str) -> String {
    format!("P_MAT5_{code} element at byte {offset}: {detail}")
}

fn portable(name: &str) -> bool {
    name.len() <= MAX_NAME
        && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && identifier(name)
        && !KEYWORDS.contains(&name)
}

fn name_rule() -> &'static str {
    "expected a non-keyword ASCII identifier of 1..48 bytes"
}

fn all_zero(bytes: &[u8]) -> bool {
    bytes.iter().all(|&byte| byte == 0)
}

fn header(file: &[u8]) -> Result<Endian> {
    if !file.starts_with(MAGIC) {
        return Err("P_MAT5_FORMAT expected a Level 5 MAT-file".into());
    }
    let head = file
        .get(..HEADER)
        .ok_or_else(|| at("FRAME", 0, "incomplete Level 5 header"))?;
    let desc = &head[..DESCRIPTION];
    let fill = desc
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(DESCRIPTION);
    if !desc[..fill].iter().all(|v| (b' '..=b'~').contains(v)) || !all_zero(&desc[fill..]) {
        return Err(
            "P_MAT5_HEADER expected printable description with optional trailing NUL fill".into(),
        );
    }
    let subsystem = &head[DESCRIPTION..124];
    if !all_zero(subsystem) && !subsystem.iter().all(|&v| v == b' ') {
        return Err("P_MAT5_HEADER subsystem data offset must be absent".into());
    }
    let endian = match &head[126..128] {
        b"IM" => Endian::Little,
        b"MI" => Endian::Big,
        _ => return Err("P_MAT5_HEADER expected IM or MI endian indicator".into()),
    };
    if endian.u16(word(head, 124)) != VERSION {
        return Err("P_MAT5_HEADER expected Level 5 version 0x0100".into());
    }
    Ok(endian)
}

fn word<const N: usize>(bytes: &[u8], start: usize) -> [u8; N] {
    // Used only within checked fixed-width header, tag and numeric payloads.
    let mut out = [0; N];
    out.copy_from_slice(&bytes[start..start + N]);
    out
}

fn aligned(n: usize) -> Option<usize> {
    n.checked_add(TAG_BYTES - 1)
        .map(|value| value & !(TAG_BYTES - 1))
}

struct Cursor<'a> {
    rest: &'a [u8],
    position: usize,
    endian: Endian,
}

#[derive(Clone, Copy)]
struct Tag<'a> {
    kind: u16,
    count: usize,
    small: Option<&'a [u8]>,
    offset: usize,
}

struct Element<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, length: usize, offset: usize, detail: &str) -> Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(length)
            .ok_or_else(|| at("LIMIT", offset, "byte offset overflow"))?;
        let (data, rest) = self
            .rest
            .split_at_checked(length)
            .ok_or_else(|| at("FRAME", offset, detail))?;
        self.rest = rest;
        self.position = end;
        Ok(data)
    }

    fn tag(&mut self) -> Result<Tag<'a>> {
        let offset = self.position;
        let raw = self.take(TAG_BYTES, offset, "incomplete data element tag")?;
        // Interpret the *whole* first u32 in the file byte order. The high
        // half is the short length, the low half the type (also on MI).
        let packed = self.endian.u32(word(raw, 0));
        let small_len = (packed >> 16) as usize;
        let kind = packed as u16;
        if !matches!(kind, 1..=7 | 9 | 12..=18) {
            return Err(at("FRAME", offset, "unknown data element type tag"));
        }
        if small_len == 0 {
            return Ok(Tag {
                kind,
                count: self.endian.u32(word(raw, 4)) as usize,
                small: None,
                offset,
            });
        }
        if small_len > 4 {
            return Err(at(
                "FRAME",
                offset,
                "small data element length exceeds four bytes",
            ));
        }
        let end = 4 + small_len;
        if !all_zero(&raw[end..]) {
            return Err(at(
                "FRAME",
                offset,
                "small data element padding must be zero",
            ));
        }
        Ok(Tag {
            kind,
            count: small_len,
            small: Some(&raw[4..end]),
            offset,
        })
    }

    fn payload(&mut self, tag: Tag<'a>) -> Result<Element<'a>> {
        if let Some(data) = tag.small {
            return Ok(Element {
                data,
                offset: tag.offset,
            });
        }
        let count = aligned(tag.count)
            .ok_or_else(|| at("LIMIT", tag.offset, "padded byte count overflow"))?;
        let part = self.take(
            count,
            tag.offset,
            "incomplete data element or alignment padding",
        )?;
        let (data, padding) = part.split_at(tag.count);
        if !all_zero(padding) {
            return Err(at(
                "FRAME",
                tag.offset,
                "regular data element padding must be zero",
            ));
        }
        Ok(Element {
            data,
            offset: tag.offset,
        })
    }

    fn required(&mut self, kind: u16, allow_small: bool, detail: &str) -> Result<Element<'a>> {
        let tag = self.tag()?;
        if tag.kind != kind || (tag.small.is_some() && !allow_small) {
            return Err(at("STORAGE", tag.offset, detail));
        }
        self.payload(tag)
    }
}

fn record_name(element: Element<'_>) -> Result<&str> {
    let name =
        std::str::from_utf8(element.data).map_err(|_| at("NAME", element.offset, name_rule()))?;
    if !portable(name) {
        return Err(at("NAME", element.offset, name_rule()));
    }
    Ok(name)
}

fn dimensions(dimension: Element<'_>, endian: Endian) -> Result<(usize, usize, usize)> {
    if dimension.data.len() != 8 {
        return Err(at(
            "SHAPE",
            dimension.offset,
            "expected exactly two dimensions",
        ));
    }
    let (rows, cols) = (
        endian.u32(word(dimension.data, 0)) as i32,
        endian.u32(word(dimension.data, 4)) as i32,
    );
    if rows <= 0 || cols <= 0 {
        return Err(at(
            "SHAPE",
            dimension.offset,
            "rows and columns must both be positive",
        ));
    }
    let (rows, cols) = (rows as usize, cols as usize);
    let count = rows
        .checked_mul(cols)
        .filter(|n| *n <= limits::MATRIX_ELEMENTS)
        .ok_or_else(|| {
            at(
                "LIMIT",
                dimension.offset,
                "matrix exceeds 100000 components",
            )
        })?;
    Ok((rows, cols, count))
}

impl Mat5 {
    /// Parses and validates every array, before any inclusion/exclusion decision.
    pub fn decode(file: &[u8]) -> Result<Self> {
        if file.len() > FILE_LIMIT {
            return Err("P_MAT5_LIMIT MAT input exceeds 2 MiB".into());
        }
        let endian = header(file)?;
        if file.len() == HEADER {
            return Err("P_MAT5_FORMAT expected at least one matrix".into());
        }
        let mut top = Cursor {
            rest: &file[HEADER..],
            position: HEADER,
            endian,
        };
        let mut variables = Vec::new();
        let mut workspace = Workspace::default();
        let mut components = 0_usize;
        while !top.rest.is_empty() {
            let tag = top.tag()?;
            if tag.kind == MI_COMPRESSED {
                // Do not inspect the opaque data or require alignment for an
                // unsupported compressed element.
                return Err(at(
                    "STORAGE",
                    tag.offset,
                    "compressed elements are unsupported",
                ));
            }
            if tag.kind != MI_MATRIX || tag.small.is_some() {
                return Err(at(
                    "STORAGE",
                    tag.offset,
                    "expected a regular miMATRIX element",
                ));
            }
            if variables.len() >= MAX_VARS {
                return Err(at("LIMIT", tag.offset, "file exceeds 128 variables"));
            }
            let matrix = top.payload(tag)?;
            let mut inner = Cursor {
                rest: matrix.data,
                position: matrix.offset + TAG_BYTES,
                endian,
            };
            let flags =
                inner.required(MI_UINT32, false, "expected regular miUINT32 array flags")?;
            if flags.data.len() != 8 {
                return Err(at("FRAME", flags.offset, "array flags must be eight bytes"));
            }
            if endian.u32(word(flags.data, 0)) != MX_DOUBLE_CLASS
                || endian.u32(word(flags.data, 4)) != 0
            {
                return Err(at(
                    "STORAGE",
                    flags.offset,
                    "expected mxDOUBLE without attributes and with zero reserved word",
                ));
            }
            let dims = inner.required(MI_INT32, false, "expected regular miINT32 dimensions")?;
            let (rows, cols, count) = dimensions(dims, endian)?;
            components = components
                .checked_add(count)
                .filter(|n| *n <= limits::WORKSPACE_SCALARS)
                .ok_or_else(|| at("LIMIT", matrix.offset, "file exceeds 200000 components"))?;
            let name = record_name(inner.required(MI_INT8, true, "expected miINT8 array name")?)?;
            if workspace.variables().contains_key(name) {
                return Err(at(
                    "NAME",
                    matrix.offset,
                    &format!("duplicate variable {name}"),
                ));
            }
            let values = inner.required(
                MI_DOUBLE,
                false,
                "expected regular miDOUBLE binary64 real payload",
            )?;
            let expected = count
                .checked_mul(8)
                .ok_or_else(|| at("LIMIT", values.offset, "numeric byte count overflow"))?;
            if values.data.len() != expected {
                return Err(at(
                    "FRAME",
                    values.offset,
                    "real payload does not match dimensions",
                ));
            }
            if !inner.rest.is_empty() {
                return Err(at(
                    "FRAME",
                    inner.position,
                    "unexpected data after real payload",
                ));
            }
            let mut real = vec![0.; count];
            for (index, &bytes) in values.data.as_chunks::<8>().0.iter().enumerate() {
                let number = endian.f64(bytes);
                if !number.is_finite() {
                    return Err(at("NONFINITE", values.offset, "non-finite real component"));
                }
                real[(index % rows) * cols + index / rows] = number;
            }
            workspace
                .insert(
                    name,
                    Matrix::new(rows, cols, real)
                        .map_err(|_| at("SHAPE", matrix.offset, "invalid dense real matrix"))?,
                )
                .map_err(|_| at("LIMIT", matrix.offset, "native workspace capacity exceeded"))?;
            variables.push(Variable {
                name: name.into(),
                rows,
                cols,
                byte_offset: matrix.offset,
            });
        }
        Ok(Self {
            source_endian: endian,
            bytes: file.len(),
            components,
            variables,
            workspace,
        })
    }

    pub fn import(&self, requested: &[&str]) -> Result<Imported> {
        let selection = select(&self.workspace, requested)?;
        let mut workspace = Workspace::default();
        for name in &selection.selected {
            workspace
                .insert(name, self.workspace.get(name)?.clone())
                .map_err(|_| "P_MAT5_LIMIT native workspace capacity exceeded")?;
        }
        Ok(Imported {
            workspace,
            selection,
        })
    }
}

fn select(workspace: &Workspace, requested: &[&str]) -> Result<Selection> {
    let vars = workspace.variables();
    if requested.len() > MAX_VARS {
        return Err("P_MAT5_SELECTION expected at most 128 selectors".into());
    }
    if vars.is_empty() {
        return Err("P_MAT5_SELECTION no variables to transfer".into());
    }
    let mut picked = BTreeSet::new();
    for &name in requested {
        if !portable(name) {
            return Err(format!(
                "P_MAT5_SELECTION invalid selector: {}",
                name_rule()
            ));
        }
        if !picked.insert(name) {
            return Err(format!("P_MAT5_SELECTION repeated selector {name}"));
        }
        if !vars.contains_key(name) {
            return Err(format!("P_MAT5_SELECTION unknown variable {name}"));
        }
    }
    let (selected, excluded) = vars
        .keys()
        .cloned()
        .partition(|name| requested.is_empty() || picked.contains(name.as_str()));
    Ok(Selection { selected, excluded })
}

fn regular(bytes: &mut Vec<u8>, kind: u16, count: usize) {
    // The encoding preflight caps the entire destination below 2 MiB.
    bytes.extend_from_slice(&u32::from(kind).to_le_bytes());
    bytes.extend_from_slice(&(count as u32).to_le_bytes());
}

fn name_size(name: &str) -> usize {
    TAG_BYTES
        + if name.len() <= 4 {
            0
        } else {
            (name.len() + TAG_BYTES - 1) & !(TAG_BYTES - 1)
        }
}

/// Canonical little-endian Level 5 writer. Fully parsed native history is
/// counted, never evaluated or embedded. Unsupported selected values refuse.
pub fn encode(workspace: &Workspace, requested: &[&str]) -> Result<Encoded> {
    let selection = select(workspace, requested)?;
    let mut total = HEADER;
    let mut components = 0_usize;
    let mut plans = Vec::new();
    for name in &selection.selected {
        if !portable(name) {
            return Err(format!("P_MAT5_NAME {name}: {}", name_rule()));
        }
        let value = workspace.numeric(name)?;
        if value.imaginary().is_some() {
            return Err(format!(
                "P_MAT5_STORAGE {name}: complex arrays are unsupported"
            ));
        }
        let values = value.real();
        let (rows, cols) = value.dims();
        if rows == 0 || cols == 0 {
            return Err(format!(
                "P_MAT5_SHAPE {name}: rows and columns must both be positive"
            ));
        }
        if values.values().iter().any(|v| !v.is_finite()) {
            return Err(format!(
                "P_MAT5_NONFINITE {name}: non-finite real component"
            ));
        }
        let count = rows
            .checked_mul(cols)
            .filter(|&n| n <= limits::MATRIX_ELEMENTS)
            .ok_or("P_MAT5_LIMIT matrix exceeds 100000 components")?;
        components = components
            .checked_add(count)
            .filter(|n| *n <= limits::WORKSPACE_SCALARS)
            .ok_or("P_MAT5_LIMIT file exceeds 200000 components")?;
        let nbytes = count
            .checked_mul(8)
            .ok_or("P_MAT5_LIMIT numeric byte count overflow")?;
        let inner = nbytes
            .checked_add(16 + 16 + TAG_BYTES + name_size(name))
            .ok_or("P_MAT5_LIMIT encoded byte count overflow")?;
        total = total
            .checked_add(TAG_BYTES)
            .and_then(|n| n.checked_add(inner))
            .filter(|&n| n <= FILE_LIMIT)
            .ok_or("P_MAT5_LIMIT encoded MAT exceeds 2 MiB")?;
        plans.push((name, values, rows, cols, nbytes, inner));
    }
    let mut bytes = Vec::with_capacity(total);
    bytes.extend_from_slice(CANONICAL_DESCRIPTION);
    bytes.resize(124, 0);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(b"IM");
    for (name, values, rows, cols, nbytes, inner) in plans {
        regular(&mut bytes, MI_MATRIX, inner);
        regular(&mut bytes, MI_UINT32, 8);
        bytes.extend_from_slice(&MX_DOUBLE_CLASS.to_le_bytes());
        bytes.extend_from_slice(&0_u32.to_le_bytes());
        regular(&mut bytes, MI_INT32, 8);
        bytes.extend_from_slice(&(rows as u32).to_le_bytes());
        bytes.extend_from_slice(&(cols as u32).to_le_bytes());
        if name.len() <= 4 {
            let packed = ((name.len() as u32) << 16) | u32::from(MI_INT8);
            bytes.extend_from_slice(&packed.to_le_bytes());
        } else {
            regular(&mut bytes, MI_INT8, name.len());
        }
        let field_end = bytes.len() + name_size(name) - if name.len() <= 4 { 4 } else { TAG_BYTES };
        bytes.extend_from_slice(name.as_bytes());
        bytes.resize(field_end, 0);
        regular(&mut bytes, MI_DOUBLE, nbytes);
        for col in 0..cols {
            for row in 0..rows {
                bytes.extend_from_slice(&values[(row, col)].to_bits().to_le_bytes());
            }
        }
    }
    debug_assert_eq!(bytes.len(), total);
    Ok(Encoded {
        bytes,
        selection,
        history_entries_omitted: workspace.history().len(),
    })
}
