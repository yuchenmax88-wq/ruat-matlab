//! Explicit two-column view of a delimited UTF-8 file. A row is never
//! reconstructed into another text format: this scanner feeds GridRows.
use super::{
    Analysis, Channel, DataResult, Error, ErrorKind, GridRows, MAX_ROWS, Row, TimeAxis, Window,
    analyze_rows, finite, record, time, utf8,
};
use std::{collections::HashSet, fmt::Write as _, io::BufRead, ops::Range};

#[path = "category.rs"]
mod category;
pub use category::{
    CategoryCount, CategoryMapping, CategoryReport, MAX_CATEGORIES, MAX_CATEGORY_BYTES,
    MAX_CATEGORY_ROWS, categories_mapped,
};

#[path = "histogram.rs"]
mod histogram;
pub use histogram::{
    HistogramMapping, HistogramRange, HistogramReport, MAX_HISTOGRAM_BINS, MAX_HISTOGRAM_ROWS,
    histogram_mapped,
};

#[path = "scatter.rs"]
mod scatter;
pub use scatter::{
    MAX_SCATTER_POINTS, MAX_SCATTER_ROWS, ScatterAxis, ScatterMapping, ScatterPoint, ScatterReport,
    scatter_mapped,
};

pub const MAX_MAPPED_FIELDS: usize = 64;
const MAX_NAME: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MappedFormat {
    delimiter: u8,
    header: bool,
}

impl MappedFormat {
    pub fn parse(delimiter: &str, header: &str) -> DataResult<Self> {
        let delimiter = match delimiter {
            "comma" => b',',
            "tab" => b'\t',
            "semicolon" => b';',
            _ => return Err(Error::new(ErrorKind::MappedOptions, None, None)),
        };
        let header = match header {
            "header" => true,
            "no-header" => false,
            _ => return Err(Error::new(ErrorKind::MappedOptions, None, None)),
        };
        Ok(Self { delimiter, header })
    }

    pub fn has_header(self) -> bool {
        self.header
    }

    pub fn delimiter_name(self) -> &'static str {
        match self.delimiter {
            b',' => "comma",
            b'\t' => "tab",
            _ => "semicolon",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnLayout {
    pub names: Vec<String>,
    pub witness: String,
}

#[derive(Clone, Debug)]
pub struct ColumnMapping {
    format: MappedFormat,
    time_column: usize,
    measurement_column: usize,
    unit: String,
    time_axis: TimeAxis,
    default_offset: Option<String>,
    witness: Option<String>,
}

impl ColumnMapping {
    pub fn format(&self) -> MappedFormat {
        self.format
    }
    pub fn time_column(&self) -> usize {
        self.time_column
    }
    pub fn measurement_column(&self) -> usize {
        self.measurement_column
    }
    pub fn unit(&self) -> &str {
        &self.unit
    }
    pub fn time_axis(&self) -> TimeAxis {
        self.time_axis
    }
    pub fn default_offset(&self) -> Option<&str> {
        self.default_offset.as_deref()
    }

    /// Column positions are physical and one based. Missing values are only
    /// blank mapped measurement cells. Other column contents have no unit.
    pub fn new(
        format: MappedFormat,
        time_column: usize,
        measurement_column: usize,
        unit: &str,
        axis: &str,
        zone: &str,
        witness: Option<&str>,
    ) -> DataResult<Self> {
        let invalid = || Error::new(ErrorKind::MappedOptions, None, None);
        if !(1..=MAX_MAPPED_FIELDS).contains(&time_column)
            || !(1..=MAX_MAPPED_FIELDS).contains(&measurement_column)
            || time_column == measurement_column
            || unit.is_empty()
            || unit.len() > 96
            || crate::Unit::parse(unit).is_err()
            || witness.is_some_and(|s| {
                s.len() > MAX_MAPPED_FIELDS * (2 * MAX_NAME + 1)
                    || !s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'.')
            })
        {
            return Err(invalid());
        }
        let (time_axis, default_offset) = match (axis, zone) {
            ("seconds", "none") => (TimeAxis::Seconds, None),
            ("timestamp", "source") => (TimeAxis::UtcUnixSeconds, None),
            ("timestamp", z) if valid_zone(z) => (TimeAxis::UtcUnixSeconds, Some(z.into())),
            _ => return Err(invalid()),
        };
        Ok(Self {
            format,
            time_column,
            measurement_column,
            unit: unit.into(),
            time_axis,
            default_offset,
            witness: witness.map(str::to_owned),
        })
    }
}

pub(super) fn valid_zone(s: &str) -> bool {
    (s == "Z" || s.len() == 6 && matches!(s.as_bytes()[0], b'+' | b'-') && s.as_bytes()[3] == b':')
        && time::utc_seconds(&format!("2000-01-01T00:00:00{s}")).is_some()
}

fn zone_less(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 19
        || (21..=26).contains(&b.len()) && b[19] == b'.' && b[20..].iter().all(u8::is_ascii_digit)
}

#[derive(Default)]
struct Scanner {
    raw: Vec<u8>,
    decoded: String,
    cells: Vec<Range<usize>>,
}

impl Scanner {
    fn scan(
        &mut self,
        input: &mut impl BufRead,
        format: MappedFormat,
        line: u64,
    ) -> DataResult<bool> {
        if !record(input, &mut self.raw, line)? {
            return Ok(false);
        }
        let text = utf8(&self.raw, line)?;
        let text = if line == 1 {
            text.strip_prefix('\u{feff}').unwrap_or(text)
        } else {
            text
        };
        let text = text.strip_suffix('\r').unwrap_or(text);
        if text.bytes().any(|b| b < 32 && b != b'\t' || b == 127) {
            return Err(Error::new(ErrorKind::MappedQuote, Some(line), None));
        }
        self.decoded.clear();
        self.cells.clear();
        let bytes = text.as_bytes();
        let sep = format.delimiter;
        let mut at = 0;
        loop {
            let field = self.cells.len() + 1;
            if field > MAX_MAPPED_FIELDS {
                return Err(Error::new(ErrorKind::MappedWidth, Some(line), Some(field)));
            }
            let mut begin = at;
            while bytes.get(begin) == Some(&b' ') {
                begin += 1;
            }
            let start = self.decoded.len();
            if bytes.get(begin) == Some(&b'"') {
                let bad = || Error::new(ErrorKind::MappedQuote, Some(line), Some(field));
                let mut chunk = begin + 1;
                at = chunk;
                loop {
                    let q = bytes[at..]
                        .iter()
                        .position(|&b| b == b'"')
                        .map(|i| i + at)
                        .ok_or_else(bad)?;
                    self.decoded.push_str(&text[chunk..q]);
                    at = q + 1;
                    if bytes.get(at) == Some(&b'"') {
                        self.decoded.push('"');
                        at += 1;
                        chunk = at;
                    } else {
                        break;
                    }
                }
                while bytes.get(at) == Some(&b' ') {
                    at += 1;
                }
                if at < bytes.len() && bytes[at] != sep {
                    return Err(bad());
                }
            } else {
                let end = bytes[at..]
                    .iter()
                    .position(|&b| b == sep)
                    .map_or(bytes.len(), |i| i + at);
                let raw = &text[at..end];
                if raw.contains('"') {
                    return Err(Error::new(ErrorKind::MappedQuote, Some(line), Some(field)));
                }
                self.decoded.push_str(raw);
                at = end;
            }
            self.cells.push(start..self.decoded.len());
            if at == bytes.len() {
                return Ok(true);
            }
            at += 1;
        }
    }

    fn cell(&self, index: usize) -> &str {
        self.decoded_cell(index).trim_ascii()
    }

    fn decoded_cell(&self, index: usize) -> &str {
        &self.decoded[self.cells[index].clone()]
    }

    fn layout(&self, format: MappedFormat) -> DataResult<ColumnLayout> {
        if self.cells.len() < 2 {
            return Err(Error::new(ErrorKind::MappedWidth, Some(1), None));
        }
        let mut names = Vec::new();
        let mut used = HashSet::new();
        let mut witness = String::new();
        for i in 0..self.cells.len() {
            let label = if format.header {
                self.cell(i).to_owned()
            } else {
                format!("Column {}", i + 1)
            };
            if label.is_empty()
                || label.len() > MAX_NAME
                || label.chars().any(char::is_control)
                || !used.insert(label.to_lowercase())
            {
                return Err(Error::new(ErrorKind::MappedHeader, Some(1), Some(i + 1)));
            }
            for b in label.bytes() {
                let _ = write!(witness, "{b:02x}");
            }
            witness.push('.');
            names.push(label);
        }
        Ok(ColumnLayout { names, witness })
    }
}

// Scientific plots with discrete raw values may not silently change a
// nonzero stored observation into zero during binary64 parsing.
fn checked_numeric_cell(
    raw: &str,
    row: u64,
    column: usize,
    underflow: ErrorKind,
) -> DataResult<Option<f64>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let value = finite(raw, row, column)?;
    if value == 0.
        && raw
            .split(['e', 'E'])
            .next()
            .is_some_and(|v| v.bytes().any(|b| (b'1'..=b'9').contains(&b)))
    {
        return Err(Error::new(underflow, Some(row), Some(column)));
    }
    Ok(Some(value))
}

pub fn inspect_columns(mut input: impl BufRead, format: MappedFormat) -> DataResult<ColumnLayout> {
    let mut scanner = Scanner::default();
    if !scanner.scan(&mut input, format, 1)? {
        return Err(Error::new(ErrorKind::Empty, None, None));
    }
    scanner.layout(format)
}

struct MappedCsv<'a, R> {
    input: R,
    mapping: &'a ColumnMapping,
    layout: ColumnLayout,
    scanner: Scanner,
    channels: [Channel; 1],
    rows: u64,
    pending: bool,
    stopped: bool,
    last: Option<f64>,
    value: [Option<f64>; 1],
    date: String,
}

impl<'a, R: BufRead> MappedCsv<'a, R> {
    fn new(mut input: R, mapping: &'a ColumnMapping) -> DataResult<Self> {
        let mut scanner = Scanner::default();
        if !scanner.scan(&mut input, mapping.format, 1)? {
            return Err(Error::new(ErrorKind::Empty, None, None));
        }
        let layout = scanner.layout(mapping.format)?;
        if mapping
            .witness
            .as_ref()
            .is_some_and(|v| v != &layout.witness)
        {
            return Err(Error::new(ErrorKind::MappedChanged, Some(1), None));
        }
        if mapping.time_column > layout.names.len()
            || mapping.measurement_column > layout.names.len()
        {
            return Err(Error::new(ErrorKind::MappedOptions, Some(1), None));
        }
        let channels = [Channel {
            name: layout.names[mapping.measurement_column - 1].clone(),
            unit: mapping.unit.clone(),
            distance_m: None,
            source_row: None,
        }];
        Ok(Self {
            input,
            mapping,
            layout,
            scanner,
            channels,
            rows: 0,
            pending: !mapping.format.header,
            stopped: false,
            last: None,
            value: [None],
            date: String::with_capacity(32),
        })
    }

    fn advance(
        &mut self,
        original: Option<&mut super::processing_source::Lexemes>,
    ) -> DataResult<Option<f64>> {
        let line = self.rows + 1 + u64::from(self.mapping.format.header);
        if self.pending {
            self.pending = false;
        } else if !self
            .scanner
            .scan(&mut self.input, self.mapping.format, line)?
        {
            return Ok(None);
        }
        if self.rows == MAX_ROWS
            || original.is_some() && self.rows == super::processing::MAX_PROCESSING_POINTS as u64
        {
            return Err(Error::new(ErrorKind::RowLimit, Some(line), None));
        }
        if self.scanner.cells.len() != self.layout.names.len() {
            return Err(Error::new(
                ErrorKind::Columns,
                Some(line),
                Some(self.scanner.cells.len().min(self.layout.names.len()) + 1),
            ));
        }
        let col = self.mapping.time_column;
        let raw = self.scanner.cell(col - 1);
        let t = match self.mapping.time_axis {
            TimeAxis::Seconds => {
                if original.is_some() {
                    super::processing_source::strict_number(raw, line, col)?
                } else {
                    finite(raw, line, col)?
                }
            }
            TimeAxis::UtcUnixSeconds => if let Some(zone) = &self.mapping.default_offset
                && zone_less(raw)
            {
                self.date.clear();
                self.date.push_str(raw);
                self.date.push_str(zone);
                time::utc_seconds(&self.date)
            } else {
                time::utc_seconds(raw)
            }
            .ok_or_else(|| Error::new(ErrorKind::Timestamp, Some(line), Some(col)))?,
        };
        if self.last.is_some_and(|p| t <= p || !(t - p).is_finite()) {
            return Err(Error::new(ErrorKind::Timeline, Some(line), Some(col)));
        }
        let field = self.mapping.measurement_column;
        let v = self.scanner.cell(field - 1);
        self.value[0] = if v.is_empty() {
            None
        } else if original.is_some() {
            Some(super::processing_source::strict_number(v, line, field)?)
        } else {
            Some(finite(v, line, field)?)
        };
        if let Some(out) = original {
            out.freeze(raw, v, line, col, field)?;
        }
        self.rows += 1;
        self.last = Some(t);
        Ok(Some(t))
    }
}

pub(super) fn read_original_samples(
    input: impl BufRead,
    mapping: &ColumnMapping,
) -> DataResult<(ColumnLayout, Vec<super::processing_source::OriginalSample>)> {
    use super::processing::SourceCell;
    use super::processing_source::{AuthoredAxis, Lexemes};
    let mut reader = MappedCsv::new(input, mapping)?;
    let mut out = Vec::new();
    loop {
        let row = reader.rows + 1 + u64::from(mapping.format.header);
        let mut tokens = Lexemes::default();
        let Some(t) = reader.advance(Some(&mut tokens))? else {
            break;
        };
        let axis = match mapping.time_axis {
            TimeAxis::Seconds => AuthoredAxis::NumericSeconds,
            TimeAxis::UtcUnixSeconds
                if mapping.default_offset.is_some()
                    && zone_less(reader.scanner.cell(mapping.time_column - 1)) =>
            {
                AuthoredAxis::TimestampDefaultOffset
            }
            TimeAxis::UtcUnixSeconds => AuthoredAxis::TimestampWithOffset,
        };
        out.push(tokens.point(
            SourceCell {
                row,
                column: mapping.time_column,
            },
            mapping.measurement_column,
            t,
            reader.value[0],
            axis,
        ));
    }
    Ok((reader.layout, out))
}

impl<R: BufRead> GridRows for MappedCsv<'_, R> {
    fn channels(&self) -> &[Channel] {
        &self.channels
    }

    fn time_axis(&self) -> TimeAxis {
        self.mapping.time_axis
    }

    fn next_row(&mut self) -> DataResult<Option<Row<'_>>> {
        if self.stopped {
            return Err(Error::new(ErrorKind::Stopped, None, None));
        }
        match self.advance(None) {
            Ok(t) => Ok(t.map(|time_s| Row {
                time_s,
                values: &self.value,
            })),
            Err(err) => {
                self.stopped = true;
                Err(err)
            }
        }
    }
}

pub fn mapped_extent(input: impl BufRead, mapping: &ColumnMapping) -> DataResult<(f64, f64)> {
    let mut reader = MappedCsv::new(input, mapping)?;
    let first = reader
        .next_row()?
        .ok_or_else(|| Error::new(ErrorKind::Empty, None, None))?
        .time_s;
    let mut last = first;
    while let Some(row) = reader.next_row()? {
        last = row.time_s;
    }
    Ok((first, last))
}

pub fn analyze_mapped(
    input: impl BufRead,
    window: Window,
    mapping: &ColumnMapping,
) -> DataResult<(Analysis, ColumnLayout)> {
    let reader = MappedCsv::new(input, mapping)?;
    let layout = reader.layout.clone();
    Ok((analyze_rows(reader, window)?, layout))
}
