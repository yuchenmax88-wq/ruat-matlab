//! A histogram counts original mapped numeric fields, not retained display samples.
use super::{ColumnLayout, MappedFormat, Scanner, checked_numeric_cell};
use crate::data::{DataResult, Error, ErrorKind, MAX_MAPPED_FIELDS};
use std::io::BufRead;

pub const MAX_HISTOGRAM_BINS: usize = 256;
pub const MAX_HISTOGRAM_ROWS: u64 = 100_000;

#[derive(Clone, Debug, PartialEq)]
pub struct HistogramRange {
    edges: Vec<f64>,
}

impl HistogramRange {
    /// The endpoints are the exact supplied f64s. Interior edges are
    /// computed once, then validated as strictly increasing. Classification
    /// compares to these exact returned edges, not a recomputed scaled index.
    pub fn new(low: f64, high: f64, bins: usize) -> DataResult<Self> {
        if !low.is_finite()
            || !high.is_finite()
            || low >= high
            || !(1..=MAX_HISTOGRAM_BINS).contains(&bins)
        {
            return Err(Error::new(ErrorKind::HistogramBounds, None, None));
        }
        let mut edges = Vec::with_capacity(bins + 1);
        edges.push(low);
        for i in 1..bins {
            let t = i as f64 / bins as f64;
            let e = if low < 0.0 && high > 0.0 {
                // Opposite-signed convex terms cannot overflow even when
                // high-low would be infinite.
                low * (1.0 - t) + high * t
            } else if t <= 0.5 {
                t.mul_add(high - low, low)
            } else {
                // Compute from the nearer endpoint. Preserve the endpoint
                // itself separately and never repair collapsed interior bins.
                (t - 1.0).mul_add(high - low, high)
            };
            if !e.is_finite() || e <= edges[i - 1] || e >= high {
                return Err(Error::new(ErrorKind::HistogramEdges, None, None));
            }
            edges.push(e);
        }
        edges.push(high);
        Ok(Self { edges })
    }

    pub fn from_tokens(low: &str, high: &str, bins: usize) -> DataResult<Self> {
        fn endpoint(raw: &str) -> DataResult<f64> {
            let invalid = || Error::new(ErrorKind::HistogramBounds, None, None);
            checked_numeric_cell(raw, 0, 0, ErrorKind::HistogramBounds)
                .map_err(|_| invalid())?
                .ok_or_else(invalid)
        }
        Self::new(endpoint(low)?, endpoint(high)?, bins)
    }

    pub fn edges(&self) -> &[f64] {
        &self.edges
    }

    fn classify(&self, value: f64) -> Bin {
        let last = self.edges.len() - 1;
        if value < self.edges[0] {
            return Bin::Below;
        }
        if value > self.edges[last] {
            return Bin::Above;
        }
        // An exact interior edge belongs to the bin on its right. The
        // final rightmost edge belongs to the last bin.
        let i = self.edges.partition_point(|edge| *edge <= value);
        Bin::Inside((i - 1).min(last - 1))
    }
}

enum Bin {
    Below,
    Inside(usize),
    Above,
}

#[derive(Clone, Debug)]
pub struct HistogramMapping {
    format: MappedFormat,
    column: usize,
    unit: String,
    witness: Option<String>,
}

impl HistogramMapping {
    pub fn new(
        format: MappedFormat,
        column: usize,
        unit: &str,
        witness: Option<&str>,
    ) -> DataResult<Self> {
        const MAX_NAME: usize = 96;
        if !(1..=MAX_MAPPED_FIELDS).contains(&column)
            || unit.is_empty()
            || unit.len() > MAX_NAME
            || crate::Unit::parse(unit).is_err()
            || witness.is_some_and(|s| {
                s.len() > MAX_MAPPED_FIELDS * (2 * MAX_NAME + 1)
                    || !s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'.')
            })
        {
            return Err(Error::new(ErrorKind::HistogramMapping, None, None));
        }
        Ok(Self {
            format,
            column,
            unit: unit.into(),
            witness: witness.map(str::to_owned),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistogramReport {
    pub layout: ColumnLayout,
    pub column: usize,
    pub name: String,
    pub unit: String,
    pub range: HistogramRange,
    pub rows: u64,
    pub missing: u64,
    pub below: u64,
    pub above: u64,
    pub counts: Vec<u64>,
}

impl HistogramReport {
    pub fn in_range(&self) -> u64 {
        self.counts.iter().sum()
    }
}

pub fn histogram_mapped(
    mut input: impl BufRead,
    map: &HistogramMapping,
    range: &HistogramRange,
) -> DataResult<HistogramReport> {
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
        return Err(Error::new(ErrorKind::HistogramMapping, Some(1), None));
    }
    let mut report = HistogramReport {
        name: layout.names[map.column - 1].clone(),
        layout,
        column: map.column,
        unit: map.unit.clone(),
        range: range.clone(),
        rows: 0,
        missing: 0,
        below: 0,
        above: 0,
        counts: vec![0; range.edges.len() - 1],
    };
    loop {
        let line = report.rows + 1 + u64::from(map.format.has_header());
        if line != 1 && !scanner.scan(&mut input, map.format, line)? {
            break;
        }
        if report.rows >= MAX_HISTOGRAM_ROWS {
            return Err(Error::new(ErrorKind::HistogramRows, Some(line), None));
        }
        if scanner.cells.len() != width {
            return Err(Error::new(
                ErrorKind::Columns,
                Some(line),
                Some(scanner.cells.len().min(width) + 1),
            ));
        }
        let token = scanner.cell(map.column - 1);
        match checked_numeric_cell(
            token,
            line,
            map.column,
            ErrorKind::HistogramNumericUnderflow,
        )? {
            None => report.missing += 1,
            Some(value) => match range.classify(value) {
                Bin::Below => report.below += 1,
                Bin::Above => report.above += 1,
                Bin::Inside(i) => report.counts[i] += 1,
            },
        }
        report.rows += 1;
    }
    if report.rows == 0 {
        return Err(Error::new(ErrorKind::Empty, None, None));
    }
    debug_assert_eq!(
        report.rows,
        report.missing + report.below + report.above + report.in_range()
    );
    Ok(report)
}
