//! A bounded subset of Level 4 MAT: finite dense IEEE doubles, no executable content.
use crate::{Matrix, Numeric, Result, Workspace, identifier, limits};
use std::collections::BTreeSet;

pub const FILE_LIMIT: usize = 2 * 1024 * 1024;
const HEADER_BYTES: usize = 20;
const VALUE_BYTES: usize = 8;
const MAX_NAME: usize = 19;
const MAX_VARS: usize = 128;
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

    fn mopt(self) -> i32 {
        match self {
            Self::Little => 0,
            Self::Big => 1000,
        }
    }

    fn int(self, word: [u8; 4]) -> i32 {
        match self {
            Self::Little => i32::from_le_bytes(word),
            Self::Big => i32::from_be_bytes(word),
        }
    }

    fn value(self, word: [u8; 8]) -> f64 {
        f64::from_bits(match self {
            Self::Little => u64::from_le_bytes(word),
            Self::Big => u64::from_be_bytes(word),
        })
    }

    fn opposite(self) -> Self {
        match self {
            Self::Little => Self::Big,
            Self::Big => Self::Little,
        }
    }

    fn initial(word: [u8; 4]) -> Result<Self> {
        let (le, be) = (Self::Little.int(word), Self::Big.int(word));
        if le == Self::Little.mopt() {
            Ok(Self::Little)
        } else if be == Self::Big.mopt() {
            Ok(Self::Big)
        } else if [le, be].into_iter().any(|v| (0..=9999).contains(&v)) {
            Err(at(
                "STORAGE",
                0,
                "unsupported MOPT; expected IEEE dense double",
            ))
        } else {
            Err(at("FORMAT", 0, "unrecognized MAT level 4 header"))
        }
    }
}

#[derive(Debug)]
pub struct Variable {
    pub name: String,
    pub rows: usize,
    pub cols: usize,
    pub complex: bool,
    pub byte_offset: usize,
}

impl Variable {
    pub fn kind(&self) -> &'static str {
        if self.complex { "complex" } else { "real" }
    }
}

#[derive(Debug)]
pub struct Mat4 {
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
    format!("P_MAT4_{code} record at byte {offset}: {detail}")
}

fn portable(name: &str) -> bool {
    name.len() <= MAX_NAME && identifier(name) && !KEYWORDS.contains(&name)
}

fn keyword_or_invalid() -> &'static str {
    "expected a non-keyword ASCII identifier of 1..19 bytes"
}

fn take<'a>(
    file: &'a [u8],
    cursor: &mut usize,
    bytes: usize,
    start: usize,
    field: &str,
) -> Result<&'a [u8]> {
    let end = cursor
        .checked_add(bytes)
        .ok_or_else(|| at("LIMIT", start, "byte offset overflow"))?;
    let part = file
        .get(*cursor..end)
        .ok_or_else(|| at("FRAME", start, field))?;
    *cursor = end;
    Ok(part)
}

fn word<const W: usize>(source: &[u8], offset: usize) -> [u8; W] {
    // All callers use fixed fields in an already checked-width header or plane.
    let mut out = [0; W];
    out.copy_from_slice(&source[offset..offset + W]);
    out
}

fn record_name(name: &[u8], offset: usize) -> Result<&str> {
    let bare = name
        .strip_suffix(b"\0")
        .ok_or_else(|| at("NAME", offset, "missing trailing name NUL"))?;
    let s = std::str::from_utf8(bare).map_err(|_| at("NAME", offset, keyword_or_invalid()))?;
    if !portable(s) {
        return Err(at("NAME", offset, keyword_or_invalid()));
    }
    Ok(s)
}

fn plane(bytes: &[u8], rows: usize, cols: usize, endian: Endian, offset: usize) -> Result<Matrix> {
    let n = rows * cols;
    let mut data = vec![0.; n];
    for col in 0..cols {
        for row in 0..rows {
            let value = endian.value(word(bytes, VALUE_BYTES * (col * rows + row)));
            if !value.is_finite() {
                return Err(at(
                    "NONFINITE",
                    offset,
                    "non-finite real or imaginary component",
                ));
            }
            data[row * cols + col] = value;
        }
    }
    Matrix::new(rows, cols, data).map_err(|_| at("SHAPE", offset, "invalid dense plane"))
}

impl Mat4 {
    /// Validates every frame and numeric component, including any later exclusion.
    pub fn decode(file: &[u8]) -> Result<Self> {
        if file.len() > FILE_LIMIT {
            return Err("P_MAT4_LIMIT MAT input exceeds 2 MiB".into());
        }
        if file.is_empty()
            || file.starts_with(b"MATLAB 5.0 MAT-file")
            || file.starts_with(b"MATLAB 7.3 MAT-file")
            || file.starts_with(b"\x89HDF\r\n\x1a\n")
        {
            return Err("P_MAT4_FORMAT expected nonempty MAT level 4 data".into());
        }
        if file.len() < HEADER_BYTES {
            return Err(at("FRAME", 0, "incomplete header"));
        }
        let source_endian = Endian::initial(word(file, 0))?;
        let mut cursor = 0;
        let mut components = 0_usize;
        let mut variables = Vec::new();
        let mut workspace = Workspace::default();
        while cursor < file.len() {
            let offset = cursor;
            let header = take(file, &mut cursor, HEADER_BYTES, offset, "incomplete header")?;
            let tag = word(header, 0);
            if source_endian.int(tag) != source_endian.mopt() {
                let opposite = source_endian.opposite();
                if opposite.int(tag) == opposite.mopt() {
                    return Err(at("STORAGE", offset, "mixed byte order is unsupported"));
                }
                return Err(at(
                    "STORAGE",
                    offset,
                    "unsupported MOPT; expected IEEE dense double",
                ));
            }
            let read_i32 = |start| source_endian.int(word(header, start));
            let (rows, cols) = (read_i32(4), read_i32(8));
            if rows <= 0 || cols <= 0 {
                return Err(at(
                    "SHAPE",
                    offset,
                    "rows and columns must both be positive",
                ));
            }
            let (rows, cols) = (rows as usize, cols as usize);
            let complex = match read_i32(12) {
                0 => false,
                1 => true,
                _ => return Err(at("FRAME", offset, "imagf must be 0 or 1")),
            };
            let name_bytes = read_i32(16);
            if !(2..=MAX_NAME as i32 + 1).contains(&name_bytes) {
                return Err(at(
                    "NAME",
                    offset,
                    "name field must be 2..20 bytes including NUL",
                ));
            }
            let n = rows
                .checked_mul(cols)
                .filter(|n| *n <= limits::MATRIX_ELEMENTS)
                .ok_or_else(|| at("LIMIT", offset, "matrix exceeds 100000 elements per plane"))?;
            let count = n
                .checked_mul(1 + usize::from(complex))
                .ok_or_else(|| at("LIMIT", offset, "component count overflow"))?;
            components = components
                .checked_add(count)
                .filter(|n| *n <= limits::WORKSPACE_SCALARS)
                .ok_or_else(|| {
                    at(
                        "LIMIT",
                        offset,
                        "file exceeds 200000 real and imaginary components",
                    )
                })?;
            if variables.len() >= MAX_VARS {
                return Err(at("LIMIT", offset, "file exceeds 128 variables"));
            }
            let plane_bytes = n
                .checked_mul(VALUE_BYTES)
                .ok_or_else(|| at("LIMIT", offset, "plane byte count overflow"))?;
            let payload = count
                .checked_mul(VALUE_BYTES)
                .ok_or_else(|| at("LIMIT", offset, "payload byte count overflow"))?;
            let name = record_name(
                take(
                    file,
                    &mut cursor,
                    name_bytes as usize,
                    offset,
                    "incomplete name field",
                )?,
                offset,
            )?;
            if workspace.variables().contains_key(name) {
                return Err(at("NAME", offset, &format!("duplicate variable {name}")));
            }
            let raw = take(
                file,
                &mut cursor,
                payload,
                offset,
                "incomplete numeric payload",
            )?;
            let (real_bytes, imaginary_bytes) = raw.split_at(plane_bytes);
            let re = plane(real_bytes, rows, cols, source_endian, offset)?;
            let value = if complex {
                let im = plane(imaginary_bytes, rows, cols, source_endian, offset)?;
                Numeric::complex(re, im)
                    .map_err(|_| at("SHAPE", offset, "invalid complex planes"))?
            } else {
                re.into()
            };
            workspace
                .insert_numeric(name, value)
                .map_err(|_| at("LIMIT", offset, "native workspace capacity exceeded"))?;
            variables.push(Variable {
                name: name.to_owned(),
                rows,
                cols,
                complex,
                byte_offset: offset,
            });
        }
        variables.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Ok(Self {
            source_endian,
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
                .insert_numeric(name, self.workspace.numeric(name)?.clone())
                .map_err(|_| "P_MAT4_LIMIT native workspace capacity exceeded")?;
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
        return Err("P_MAT4_SELECTION expected at most 128 selectors".into());
    }
    if vars.is_empty() {
        return Err("P_MAT4_SELECTION no variables to transfer".into());
    }
    let mut picked = BTreeSet::new();
    for &name in requested {
        if !portable(name) {
            return Err(format!(
                "P_MAT4_SELECTION invalid selector: {}",
                keyword_or_invalid()
            ));
        }
        if !picked.insert(name) {
            return Err(format!("P_MAT4_SELECTION repeated selector {name}"));
        }
        if !vars.contains_key(name) {
            return Err(format!("P_MAT4_SELECTION unknown variable {name}"));
        }
    }
    let (selected, excluded) = vars
        .keys()
        .cloned()
        .partition(|name| requested.is_empty() || picked.contains(name.as_str()));
    Ok(Selection { selected, excluded })
}

/// Writes canonical little-endian MAT with sorted names. History is data in the
/// source workspace only; neither this codec nor the exchange CLI evaluates it.
pub fn encode(workspace: &Workspace, requested: &[&str]) -> Result<Encoded> {
    let selection = select(workspace, requested)?;
    let mut total = 0_usize;
    for name in &selection.selected {
        if !portable(name) {
            return Err(format!("P_MAT4_NAME {name}: {}", keyword_or_invalid()));
        }
        let value = workspace.numeric(name)?;
        let record = value
            .storage()
            .checked_mul(VALUE_BYTES)
            .and_then(|n| n.checked_add(HEADER_BYTES + name.len() + 1))
            .ok_or("P_MAT4_LIMIT encoded byte count overflow")?;
        total = total
            .checked_add(record)
            .filter(|n| *n <= FILE_LIMIT)
            .ok_or("P_MAT4_LIMIT encoded MAT exceeds 2 MiB")?;
    }
    let mut bytes = Vec::with_capacity(total);
    for name in &selection.selected {
        let value = workspace.numeric(name)?;
        let (rows, cols) = value.dims();
        let rows_i32 = i32::try_from(rows).map_err(|_| "P_MAT4_LIMIT row count out of range")?;
        let cols_i32 = i32::try_from(cols).map_err(|_| "P_MAT4_LIMIT column count out of range")?;
        let name_i32 =
            i32::try_from(name.len() + 1).map_err(|_| "P_MAT4_LIMIT name count out of range")?;
        for x in [
            0,
            rows_i32,
            cols_i32,
            i32::from(value.imaginary().is_some()),
            name_i32,
        ] {
            bytes.extend_from_slice(&x.to_le_bytes());
        }
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
        for matrix in std::iter::once(value.real()).chain(value.imaginary()) {
            for col in 0..cols {
                for row in 0..rows {
                    bytes.extend_from_slice(&matrix[(row, col)].to_bits().to_le_bytes());
                }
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
