//! Exact first-seen frequencies over one decoded mapped text column.
use super::{ColumnLayout, MAX_NAME, MappedFormat, Scanner};
use crate::data::{DataResult, Error, ErrorKind, MAX_MAPPED_FIELDS};
use std::{collections::HashMap, io::BufRead};

pub const MAX_CATEGORY_ROWS: u64 = 100_000;
pub const MAX_CATEGORIES: usize = 32;
pub const MAX_CATEGORY_BYTES: usize = 96;

#[derive(Clone, Debug)]
pub struct CategoryMapping {
    format: MappedFormat,
    column: usize,
    witness: Option<String>,
}

impl CategoryMapping {
    pub fn new(format: MappedFormat, column: usize, witness: Option<&str>) -> DataResult<Self> {
        if !(1..=MAX_MAPPED_FIELDS).contains(&column)
            || witness.is_some_and(|s| {
                s.len() > MAX_MAPPED_FIELDS * (2 * MAX_NAME + 1)
                    || !s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'.')
            })
        {
            return Err(Error::new(ErrorKind::CategoryMapping, None, None));
        }
        Ok(Self {
            format,
            column,
            witness: witness.map(str::to_owned),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryCount {
    pub label: String,
    pub count: u64,
    pub first_row: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryReport {
    pub layout: ColumnLayout,
    pub column: usize,
    pub rows: u64,
    pub missing: u64,
    pub counts: Vec<CategoryCount>,
}

impl CategoryReport {
    pub fn counted(&self) -> u64 {
        self.counts.iter().map(|c| c.count).sum()
    }
}

/// Count every original row; preserve exact decoded nonblank text and first
/// physical encounter order. Empty/ASCII-blank fields are separate missing.
/// An inspected header without data gives a valid zero-row report.
pub fn categories_mapped(
    mut input: impl BufRead,
    map: &CategoryMapping,
) -> DataResult<CategoryReport> {
    let mut scanner = Scanner::default();
    if !scanner.scan(&mut input, map.format, 1)? {
        return Err(Error::new(ErrorKind::Empty, None, None));
    }
    let layout = scanner.layout(map.format)?;
    if map.witness.as_ref().is_some_and(|w| w != &layout.witness) {
        return Err(Error::new(ErrorKind::MappedChanged, Some(1), None));
    }
    let width = layout.names.len();
    if map.column > width {
        return Err(Error::new(
            ErrorKind::CategoryMapping,
            Some(1),
            Some(map.column),
        ));
    }
    let mut out = CategoryReport {
        layout,
        column: map.column,
        rows: 0,
        missing: 0,
        counts: Vec::new(),
    };
    let mut ids = HashMap::<String, usize>::new();
    loop {
        let line = out.rows + 1 + u64::from(map.format.has_header());
        if line != 1 && !scanner.scan(&mut input, map.format, line)? {
            break;
        }
        if out.rows >= MAX_CATEGORY_ROWS {
            return Err(Error::new(ErrorKind::CategoryRows, Some(line), None));
        }
        if scanner.cells.len() != width {
            return Err(Error::new(
                ErrorKind::Columns,
                Some(line),
                Some(scanner.cells.len().min(width) + 1),
            ));
        }
        let label = scanner.decoded_cell(map.column - 1);
        if label.trim_ascii().is_empty() {
            out.missing += 1;
        } else if label.len() > MAX_CATEGORY_BYTES {
            return Err(Error::new(
                ErrorKind::CategoryLabel,
                Some(line),
                Some(map.column),
            ));
        } else if let Some(&i) = ids.get(label) {
            out.counts[i].count += 1;
        } else {
            if out.counts.len() >= MAX_CATEGORIES {
                return Err(Error::new(
                    ErrorKind::CategoryLimit,
                    Some(line),
                    Some(map.column),
                ));
            }
            ids.insert(label.to_owned(), out.counts.len());
            out.counts.push(CategoryCount {
                label: label.to_owned(),
                count: 1,
                first_row: line,
            });
        }
        out.rows += 1;
    }
    debug_assert_eq!(out.rows, out.missing + out.counted());
    Ok(out)
}
