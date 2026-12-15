//! Bounded read-only queries over the already validated workspace snapshot.
//!
//! Do not evaluate Workspace history or script source. Units are not encoded
//! in the workspace formats, even when the project also has model parameters.
use ruat::{
    Matrix, Numeric, Result, Workspace,
    engineering_project::{Asset, EngineeringProject},
    report::quote,
};
use std::{ffi::OsString, fmt::Write};

const TILE: usize = 8;
const MAX_QUERY_BYTES: usize = 128;

// The shared parser checks finiteness but accepts a nonzero decimal which
// f64 parsing rounds to zero. For previews, guard decimal tokens before running
// it. This does not change native expression/arithmetic semantics, and the
// native parser still rejects malformed expressions and trailing input.
fn reject_underflowing_literals(expression: &str) -> Result<()> {
    let mut cursor = 0;
    let bytes = expression.as_bytes();
    while let Some(&byte) = bytes.get(cursor) {
        let start = cursor;
        cursor += 1;
        if byte.is_ascii_alphabetic() {
            // An identifier (possibly followed by '-') is not an exponent.
            while bytes
                .get(cursor)
                .is_some_and(|next| next.is_ascii_alphanumeric() || *next == b'_')
            {
                cursor += 1;
            }
        } else if byte.is_ascii_digit() || byte == b'.' {
            // Match the native decimal token's dotted-operator boundary.
            if byte == b'.' && matches!(bytes.get(cursor), Some(b'*' | b'/' | b'^' | b'\'')) {
                continue;
            }
            while let Some(&next) = bytes.get(cursor) {
                if next == b'.' && matches!(bytes.get(cursor + 1), Some(b'*' | b'/' | b'^' | b'\''))
                {
                    break;
                }
                if !(next.is_ascii_digit()
                    || matches!(next, b'.' | b'e' | b'E')
                    || (matches!(next, b'+' | b'-') && matches!(bytes[cursor - 1], b'e' | b'E')))
                {
                    break;
                }
                cursor += 1;
            }
            let token = &expression[start..cursor];
            if token.parse::<f64>().is_ok_and(|value| value == 0.)
                && nonzero_decimal_mantissa(token)
            {
                return Err(format!("numeric literal {token} underflows to zero"));
            }
        }
    }
    Ok(())
}

fn nonzero_decimal_mantissa(raw: &str) -> bool {
    let mantissa = raw.split(['e', 'E']).next().unwrap_or_default();
    mantissa.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

fn finite(raw: &str) -> Result<f64> {
    let value = raw
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or("expected a finite decimal matrix entry")?;
    if value == 0. && nonzero_decimal_mantissa(raw) {
        return Err("matrix entry underflows to zero".into());
    }
    Ok(value)
}

pub fn edit(p: &EngineeringProject, patch: &OsString) -> Result<EngineeringProject> {
    let command = patch.to_str().ok_or("expected ASCII matrix patch")?;
    if !command.is_ascii() || command.len() > 192 {
        return Err("matrix patch must be ASCII up to 192 bytes".into());
    }
    let words: Vec<_> = command.split_ascii_whitespace().collect();
    let ["cell", name, row, col, real, tail @ ..] = words.as_slice() else {
        return Err("expected cell NAME ROW COL REAL [IMAG]".into());
    };
    let imag = match tail {
        [] => None,
        [v] => Some(finite(v)?),
        _ => return Err("expected cell NAME ROW COL REAL [IMAG]".into()),
    };
    p.with_workspace_cell(name, index(row)?, index(col)?, finite(real)?, imag)
}

fn metadata(name: &str, value: &Numeric) -> String {
    let (rows, cols) = value.dims();
    let dtype = if value.imaginary().is_some() {
        "complex128"
    } else {
        "float64"
    };
    format!(
        r#"{{"name":{},"dtype":"{dtype}","rows":{rows},"cols":{cols},"unit":null}}"#,
        quote(name)
    )
}

fn index(word: &str) -> Result<usize> {
    if word.is_empty() || !word.bytes().all(|b| b.is_ascii_digit()) {
        return Err("expected positive decimal workspace indices and sizes".into());
    }
    word.parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| "expected positive decimal workspace indices and sizes".into())
}

#[derive(Clone, Copy)]
struct Tile {
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
}

impl Tile {
    fn contained(self, r: usize, c: usize) -> bool {
        self.rows <= TILE
            && self.cols <= TILE
            && self.row.checked_add(self.rows - 1).is_some_and(|x| x <= r)
            && self.col.checked_add(self.cols - 1).is_some_and(|x| x <= c)
    }

    fn serialize(self, matrix: &Matrix) -> String {
        let (_, width) = matrix.dims();
        let mut data = String::from("[");
        for i in 0..self.rows {
            let start = (self.row - 1 + i) * width + self.col - 1;
            for (j, v) in matrix.values()[start..start + self.cols].iter().enumerate() {
                if i != 0 || j != 0 {
                    data.push(',');
                }
                // Scientific decimal strings preserve the original f64
                // round-trip value without UI-specific numeric conversion.
                if (*v != 0. && v.abs() < 1e-6) || v.abs() >= 1e12 {
                    let _ = write!(data, r#""{v:e}""#);
                } else {
                    let _ = write!(data, r#""{v}""#);
                }
            }
        }
        data.push(']');
        data
    }
}

/// Evaluate one native scalar expression against only the saved variables in
/// this frozen graph envelope. The temporary parser result and history are
/// never returned as a project or as a stageable workspace slice.
pub fn preview(p: &EngineeringProject, args: &[OsString]) -> Result<u8> {
    let [arg] = args else {
        return Err("expected exactly one native workspace preview expression".into());
    };
    let expression = arg.to_str().ok_or("expected ASCII workspace expression")?;
    if expression.len() > MAX_QUERY_BYTES
        || expression.trim().is_empty()
        || expression
            .bytes()
            .any(|byte| !(0x20..=0x7e).contains(&byte) || matches!(byte, b'=' | b';' | b'%'))
    {
        return Err(
            "preview requires one nonempty ASCII expression up to 128 bytes without assignment, statement separators or comments"
                .into(),
        );
    }
    reject_underflowing_literals(expression)?;
    if p.graph().is_none()
        || p.assets().get(Asset::Canvas).is_some()
        || p.assets().get(Asset::Reference).is_some()
    {
        return Err(
            "preview requires a saved graph without a canvas draft or fixed verification reference"
                .into(),
        );
    }
    let source = p
        .workspace()
        .filter(|_| p.assets().get(Asset::Workspace).is_some())
        .ok_or("preview requires an independent saved workspace asset")?;

    // Never copy or evaluate history. Keep a previously saved 'ans'
    // readable as an input, but only overwrite it in this disposable copy.
    let mut scratch = Workspace::default();
    for (name, value) in source.variables() {
        scratch.insert_numeric(name, value.clone())?;
    }
    scratch.eval(expression)?;
    let value = scratch
        .numeric("ans")?
        .scalar()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or("preview result must be one finite real scalar")?;
    let display = if (value != 0. && value.abs() < 1e-6) || value.abs() >= 1e12 {
        format!("{value:e}")
    } else {
        value.to_string()
    };
    println!(
        r#"{{"schema":1,"operation":"workspace-eval-preview","status":"ok","origin":"frozen_attached","read_only":true,"result":{{"kind":"real_scalar","dtype":"float64","value":{},"binary64":"{:016x}","unit":null}}}}"#,
        quote(&display),
        value.to_bits()
    );
    Ok(0)
}

pub fn query(p: &EngineeringProject, args: &[OsString]) -> Result<u8> {
    let [command] = args else {
        return Err("expected one workspace query".into());
    };
    let command = command.to_str().ok_or("expected ASCII workspace query")?;
    if command.len() > MAX_QUERY_BYTES || !command.is_ascii() {
        return Err("workspace query must be ASCII up to 128 bytes".into());
    }
    let ws = p.workspace();
    let origin = if ws.is_none() {
        "none"
    } else if p.assets().get(Asset::Workspace).is_some() {
        "attached"
    } else {
        "embedded"
    };
    let words: Vec<_> = command.split_ascii_whitespace().collect();
    let reply = match words.as_slice() {
        ["vars"] => {
            let items = ws
                .into_iter()
                .flat_map(|w| w.variables())
                .map(|(name, value)| metadata(name, value))
                .collect::<Vec<_>>()
                .join(",");
            format!(r#"{{"kind":"variables","items":[{items}]}}"#)
        }
        ["show", name, range @ ..] if range.is_empty() || range.len() == 4 => {
            if name.len() > 48
                || !name.starts_with(|c: char| c.is_ascii_alphabetic())
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return Err("expected a stored workspace variable name".into());
            }
            let value = ws
                .ok_or("no workspace attached to this project")?
                .numeric(name)?;
            let (r, c) = value.dims();
            let tile = match range {
                [] => Tile {
                    row: 1,
                    col: 1,
                    rows: r.min(TILE),
                    cols: c.min(TILE),
                },
                [row, col, rows, cols] => Tile {
                    row: index(row)?,
                    col: index(col)?,
                    rows: index(rows)?,
                    cols: index(cols)?,
                },
                _ => unreachable!("query shape checked"),
            };
            if tile.rows > TILE || tile.cols > TILE {
                return Err("workspace view is limited to 8 rows by 8 columns".into());
            }
            if !tile.contained(r, c) {
                return Err(format!("workspace range must fit {r} rows by {c} columns"));
            }
            let meta = metadata(name, value);
            let real = tile.serialize(value.real());
            let imag = value
                .imaginary()
                .map_or_else(|| "null".into(), |m| tile.serialize(m));
            let Tile {
                row,
                col,
                rows,
                cols,
            } = tile;
            format!(
                r#"{{"kind":"slice","item":{meta},"row":{row},"col":{col},"rows":{rows},"cols":{cols},"real":{real},"imag":{imag}}}"#
            )
        }
        _ => return Err("use vars or show NAME [ROW COL ROWS COLS]".into()),
    };
    println!(
        r#"{{"schema":1,"operation":"workspace-query","status":"ok","origin":"{origin}","result":{reply}}}"#
    );
    Ok(0)
}
