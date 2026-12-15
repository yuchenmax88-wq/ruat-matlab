//! Opt-in original sample capture for processing. Plotting and analysis still
//! use their existing readers. A projection or a plotting bin is not a sample.
use super::processing::{
    self, LineFit, MAX_PROCESSING_POINTS, ProcessingOptions, ProcessingPoint, ProcessingResult,
    Reading, SmoothedSeries, SourceCell,
};
use super::{
    ColumnMapping, CsvReader, DataResult, Error, ErrorKind, TimeAxis, finite, mapped, record, time,
    utf8,
};
use std::io::BufRead;

const TOKEN_BYTES: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExcelSystem {
    Y1900,
    Y1904,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbookSelection {
    pub sha256: String,
    pub sheet: String,
    pub row_first: u64,
    pub row_last: u64,
    pub col_first: usize,
    pub col_last: usize,
    pub time_column: usize,
    pub measurement_column: usize,
    pub unit: String,
    pub date_system: ExcelSystem,
    /// None means authored numeric seconds. Some means a confirmed Excel
    /// serial-day projection, rounded to whole civil microseconds by the CLR.
    pub serial_fixed_offset: Option<String>,
}

impl WorkbookSelection {
    pub fn range(&self) -> String {
        format!(
            "{}{}:{}{}",
            a1(self.col_first),
            self.row_first,
            a1(self.col_last),
            self.row_last
        )
    }

    fn axis(&self) -> TimeAxis {
        if self.serial_fixed_offset.is_some() {
            TimeAxis::UtcUnixSeconds
        } else {
            TimeAxis::Seconds
        }
    }

    fn validate(&self) -> DataResult<()> {
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || self.sheet.is_empty()
            || self.sheet.encode_utf16().count() > 31
            || self
                .sheet
                .chars()
                .any(|x| x.is_control() || "[]:*?/\\\\".contains(x))
            || self.row_first == 0
            || self.row_last < self.row_first
            || self.row_last > 1_048_576
            || self.row_last - self.row_first >= MAX_PROCESSING_POINTS as u64
            || self.col_first == 0
            || self.col_last < self.col_first
            || self.col_last > 16_384
            || !(self.col_first..=self.col_last).contains(&self.time_column)
            || !(self.col_first..=self.col_last).contains(&self.measurement_column)
            || self.time_column == self.measurement_column
            || self.unit.len() > TOKEN_BYTES
            || crate::Unit::parse(&self.unit).is_err()
            || self
                .serial_fixed_offset
                .as_deref()
                .is_some_and(|z| !mapped::valid_zone(z))
        {
            return Err(Error::new(ErrorKind::SampleSource, None, None));
        }
        Ok(())
    }
}

fn a1(mut col: usize) -> String {
    let mut out = Vec::new();
    while col > 0 {
        col -= 1;
        out.push(char::from(b'A' + (col % 26) as u8));
        col /= 26;
    }
    out.into_iter().rev().collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    CanonicalCsv {
        measurement: String,
    },
    MappedText {
        time_label: String,
        measurement_label: String,
        layout_witness: String,
    },
    /// Exact physical worksheet range of the already frozen projection. This
    /// core does not read ZIP/XML, infer styles, or certify a caller's digest.
    Workbook(WorkbookSelection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthoredAxis {
    NumericSeconds,
    TimestampWithOffset,
    TimestampDefaultOffset,
    ExcelSerialDays,
}

impl AuthoredAxis {
    pub fn label(self) -> &'static str {
        match self {
            Self::NumericSeconds => "numeric_seconds",
            Self::TimestampWithOffset => "timestamp_with_offset",
            Self::TimestampDefaultOffset => "timestamp_default_offset",
            Self::ExcelSerialDays => "excel_serial_days",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OriginalSample {
    pub measurement: ProcessingPoint,
    pub time_cell: SourceCell,
    pub authored_axis: AuthoredAxis,
    /// Authored cell token after the existing delimiter/quote scanner.
    pub original_time: String,
    pub original_measurement: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OriginalSeries {
    pub origin: Origin,
    pub time_axis: TimeAxis,
    pub unit: String,
    pub default_offset: Option<String>,
    samples: Vec<OriginalSample>,
}

impl OriginalSeries {
    pub fn samples(&self) -> &[OriginalSample] {
        &self.samples
    }

    pub fn fit(&self, start: f64, end: f64, max_gap: Option<f64>) -> ProcessingResult<LineFit> {
        let points: Vec<_> = self.samples.iter().map(|p| p.measurement).collect();
        processing::fit_line(&points, self.options(start, end, max_gap))
    }

    pub fn smooth(
        &self,
        start: f64,
        end: f64,
        max_gap: Option<f64>,
        width: usize,
    ) -> ProcessingResult<SmoothedSeries> {
        let points: Vec<_> = self.samples.iter().map(|p| p.measurement).collect();
        processing::smooth_full_windows(&points, self.options(start, end, max_gap), width)
    }

    fn options(&self, start_s: f64, end_s: f64, max_gap_s: Option<f64>) -> ProcessingOptions<'_> {
        ProcessingOptions {
            unit: &self.unit,
            time_axis: self.time_axis,
            start_s,
            end_s,
            max_gap_s,
        }
    }
}

pub(super) fn nonzero_mantissa(raw: &str) -> bool {
    raw.split(['e', 'E'])
        .next()
        .is_some_and(|x| x.bytes().any(|b| (b'1'..=b'9').contains(&b)))
}

fn cap_token(raw: &str, row: u64, column: usize) -> DataResult<()> {
    if raw.len() > TOKEN_BYTES || !raw.is_ascii() || raw.bytes().any(|b| b.is_ascii_control()) {
        return Err(Error::new(ErrorKind::SampleToken, Some(row), Some(column)));
    }
    Ok(())
}

pub(super) fn strict_number(raw: &str, row: u64, column: usize) -> DataResult<f64> {
    cap_token(raw, row, column)?;
    let value = finite(raw, row, column)?;
    if value == 0. && nonzero_mantissa(raw) {
        return Err(Error::new(
            ErrorKind::SampleUnderflow,
            Some(row),
            Some(column),
        ));
    }
    Ok(value)
}

#[derive(Default)]
pub(super) struct Lexemes {
    time: String,
    value: Option<String>,
}

impl Lexemes {
    pub(super) fn freeze(
        &mut self,
        raw_time: &str,
        raw_value: &str,
        row: u64,
        time_col: usize,
        value_col: usize,
    ) -> DataResult<()> {
        cap_token(raw_time, row, time_col)?;
        cap_token(raw_value, row, value_col)?;
        self.time = raw_time.into();
        self.value = (!raw_value.is_empty()).then(|| raw_value.into());
        Ok(())
    }

    pub(super) fn point(
        self,
        time_cell: SourceCell,
        measure_col: usize,
        time_s: f64,
        value: Option<f64>,
        authored_axis: AuthoredAxis,
    ) -> OriginalSample {
        OriginalSample {
            measurement: ProcessingPoint {
                source: SourceCell {
                    row: time_cell.row,
                    column: measure_col,
                },
                time_s,
                reading: value.map_or(Reading::Missing, Reading::Observed),
            },
            time_cell,
            authored_axis,
            original_time: self.time,
            original_measurement: self.value,
        }
    }
}

pub fn canonical(input: impl BufRead, measurement_column: usize) -> DataResult<OriginalSeries> {
    let mut reader = CsvReader::with_row_limit(input, MAX_PROCESSING_POINTS as u64)?;
    let index = measurement_column
        .checked_sub(2)
        .filter(|&i| i < reader.channels().len())
        .ok_or_else(|| Error::new(ErrorKind::SampleSource, Some(1), Some(measurement_column)))?;
    let channel = reader.channels()[index].clone();
    let axis = reader.time_axis();
    let mut samples = Vec::new();
    while let Some(point) = reader.next_original_sample(measurement_column)? {
        samples.push(point);
    }
    complete(
        samples,
        Origin::CanonicalCsv {
            measurement: channel.name,
        },
        axis,
        channel.unit,
        None,
    )
}

pub fn mapped_text(input: impl BufRead, mapping: &ColumnMapping) -> DataResult<OriginalSeries> {
    let (layout, samples) = mapped::read_original_samples(input, mapping)?;
    complete(
        samples,
        Origin::MappedText {
            time_label: layout.names[mapping.time_column() - 1].clone(),
            measurement_label: layout.names[mapping.measurement_column() - 1].clone(),
            layout_witness: layout.witness,
        },
        mapping.time_axis(),
        mapping.unit().into(),
        mapping.default_offset().map(str::to_owned),
    )
}

fn complete(
    samples: Vec<OriginalSample>,
    origin: Origin,
    time_axis: TimeAxis,
    unit: String,
    default_offset: Option<String>,
) -> DataResult<OriginalSeries> {
    if samples.is_empty() {
        return Err(Error::new(ErrorKind::Empty, None, None));
    }
    Ok(OriginalSeries {
        samples,
        origin,
        time_axis,
        unit,
        default_offset,
    })
}

/// Trusted adapter handoff, not workbook bytes. Every physical row contributes
/// exactly one TSV record: authored time, projected time, original raw reading.
/// Only Excel serial mode changes time tokens. UTC spelling is explicitly Z.
/// The existing managed XLSX adapter, not this parser, establishes correspondence
/// between the original decimal serial and its rounded civil timestamp.
pub fn frozen_workbook(
    mut input: impl BufRead,
    source: WorkbookSelection,
) -> DataResult<OriginalSeries> {
    source.validate()?;
    let mut line = Vec::with_capacity(256);
    let mut prior: Option<f64> = None;
    let mut points = Vec::new();
    let axis = source.axis();
    for row in source.row_first..=source.row_last {
        if !record(&mut input, &mut line, row)? {
            return Err(Error::new(ErrorKind::SampleSource, Some(row), None));
        }
        let invalid = || Error::new(ErrorKind::SampleSource, Some(row), None);
        let raw = utf8(&line, row)?;
        let mut cols = raw.trim_end_matches('\r').split('\t');
        let authored = cols.next().ok_or_else(invalid)?;
        let projected = cols.next().ok_or_else(invalid)?;
        let measurement = cols.next().ok_or_else(invalid)?;
        if cols.next().is_some() {
            return Err(invalid());
        }
        let n = strict_number(authored, row, source.time_column)?;
        let (time_value, kind) = if axis == TimeAxis::Seconds {
            if authored != projected {
                return Err(invalid());
            }
            (n, AuthoredAxis::NumericSeconds)
        } else {
            if !(0. ..=3_000_000.).contains(&n)
                || (source.date_system == ExcelSystem::Y1900 && (60. ..61.).contains(&n))
                || !projected.ends_with('Z')
            {
                return Err(invalid());
            }
            (
                time::utc_seconds(projected).ok_or_else(|| {
                    Error::new(ErrorKind::Timestamp, Some(row), Some(source.time_column))
                })?,
                AuthoredAxis::ExcelSerialDays,
            )
        };
        if prior.is_some_and(|v| time_value <= v || !(time_value - v).is_finite()) {
            return Err(Error::new(
                ErrorKind::Timeline,
                Some(row),
                Some(source.time_column),
            ));
        }
        let mut lex = Lexemes::default();
        lex.freeze(
            authored,
            measurement,
            row,
            source.time_column,
            source.measurement_column,
        )?;
        let y = if measurement.is_empty() {
            None
        } else {
            Some(strict_number(measurement, row, source.measurement_column)?)
        };
        points.push(lex.point(
            SourceCell {
                row,
                column: source.time_column,
            },
            source.measurement_column,
            time_value,
            y,
            kind,
        ));
        prior = Some(time_value);
    }
    if record(&mut input, &mut line, source.row_last + 1)? {
        return Err(Error::new(
            ErrorKind::SampleSource,
            Some(source.row_last + 1),
            None,
        ));
    }
    let unit = source.unit.clone();
    let zone = source.serial_fixed_offset.clone();
    complete(points, Origin::Workbook(source), axis, unit, zone)
}
