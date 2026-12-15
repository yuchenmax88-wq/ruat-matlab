//! Bounded paired observations, not chronological samples or a binned trace.
use super::{ColumnLayout, MappedFormat, Scanner, checked_numeric_cell};
use crate::data::{DataResult, Error, ErrorKind, MAX_MAPPED_FIELDS};
use std::io::BufRead;

pub const MAX_SCATTER_POINTS: usize = 4096;
pub const MAX_SCATTER_ROWS: u64 = 100_000;
const MAX_LABEL_BYTES: usize = 96;

#[derive(Clone, Debug)]
pub struct ScatterMapping {
    format: MappedFormat,
    x_col: usize,
    y_col: usize,
    x_unit: String,
    y_unit: String,
    witness: Option<String>,
}

impl ScatterMapping {
    /// Columns are one-based physical fields; each axis has its own
    /// explicitly declared unit. Units are validated but never converted.
    pub fn new(
        format: MappedFormat,
        x_col: usize,
        y_col: usize,
        x_unit: &str,
        y_unit: &str,
        witness: Option<&str>,
    ) -> DataResult<Self> {
        if !(1..=MAX_MAPPED_FIELDS).contains(&x_col)
            || !(1..=MAX_MAPPED_FIELDS).contains(&y_col)
            || x_col == y_col
            || [x_unit, y_unit].iter().any(|u| {
                u.is_empty() || u.len() > MAX_LABEL_BYTES || crate::Unit::parse(u).is_err()
            })
            || witness.is_some_and(|s| {
                s.len() > MAX_MAPPED_FIELDS * (2 * MAX_LABEL_BYTES + 1)
                    || !s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'.')
            })
        {
            return Err(Error::new(ErrorKind::ScatterOptions, None, None));
        }
        Ok(Self {
            format,
            x_col,
            y_col,
            x_unit: x_unit.into(),
            y_unit: y_unit.into(),
            witness: witness.map(str::to_owned),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScatterAxis {
    pub column: usize,
    pub name: String,
    pub unit: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScatterPoint {
    pub source_row: u64,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScatterReport {
    pub layout: ColumnLayout,
    pub x: ScatterAxis,
    pub y: ScatterAxis,
    pub rows: u64,
    /// Counts are disjoint. The points and these counts cover every
    /// validated data row; there is no hidden sampling.
    pub missing_x_only: u64,
    pub missing_y_only: u64,
    pub missing_both: u64,
    pub points: Vec<ScatterPoint>,
}

fn coordinate(raw: &str, row: u64, column: usize) -> DataResult<Option<f64>> {
    checked_numeric_cell(raw, row, column, ErrorKind::ScatterUnderflow)
}

pub fn scatter_mapped(mut input: impl BufRead, map: &ScatterMapping) -> DataResult<ScatterReport> {
    let mut scanner = Scanner::default();
    if !scanner.scan(&mut input, map.format, 1)? {
        return Err(Error::new(ErrorKind::Empty, None, None));
    }
    let layout = scanner.layout(map.format)?;
    if map.witness.as_ref().is_some_and(|w| w != &layout.witness) {
        return Err(Error::new(ErrorKind::MappedChanged, Some(1), None));
    }
    let width = layout.names.len();
    if map.x_col > width || map.y_col > width {
        return Err(Error::new(ErrorKind::ScatterOptions, Some(1), None));
    }
    let mut report = ScatterReport {
        x: ScatterAxis {
            column: map.x_col,
            name: layout.names[map.x_col - 1].clone(),
            unit: map.x_unit.clone(),
        },
        y: ScatterAxis {
            column: map.y_col,
            name: layout.names[map.y_col - 1].clone(),
            unit: map.y_unit.clone(),
        },
        layout,
        rows: 0,
        missing_x_only: 0,
        missing_y_only: 0,
        missing_both: 0,
        points: Vec::new(),
    };
    loop {
        let row = report.rows + 1 + u64::from(map.format.has_header());
        if row != 1 && !scanner.scan(&mut input, map.format, row)? {
            break;
        }
        if report.rows >= MAX_SCATTER_ROWS {
            return Err(Error::new(ErrorKind::ScatterRows, Some(row), None));
        }
        if scanner.cells.len() != width {
            return Err(Error::new(
                ErrorKind::Columns,
                Some(row),
                Some(scanner.cells.len().min(width) + 1),
            ));
        }
        let x = coordinate(scanner.cell(map.x_col - 1), row, map.x_col)?;
        let y = coordinate(scanner.cell(map.y_col - 1), row, map.y_col)?;
        match (x, y) {
            (Some(x), Some(y)) => {
                if report.points.len() == MAX_SCATTER_POINTS {
                    return Err(Error::new(ErrorKind::ScatterPoints, Some(row), None));
                }
                report.points.push(ScatterPoint {
                    source_row: row,
                    x,
                    y,
                });
            }
            (Some(_), None) => report.missing_y_only += 1,
            (None, Some(_)) => report.missing_x_only += 1,
            (None, None) => report.missing_both += 1,
        }
        report.rows += 1;
    }
    if report.rows == 0 {
        return Err(Error::new(ErrorKind::Empty, None, None));
    }
    Ok(report)
}
