//! Streaming time-series analysis without modifying source data.
//!
//! The first field is time_s (finite seconds) or timestamp (offset required).
//! Times strictly increase. Other fields are unique name[unit], with optional
//! @distance_m (for example @20m) for spatial projection. This is a narrow UTF-8 CSV
//! dialect: no quoting, no embedded newlines, and only empty cells are missing.
//! Analysis uses every f64 sample, independently of the plotting window.
use std::{
    error::Error as StdError,
    fmt,
    io::{self, BufRead, Write},
};

mod capture;
pub use capture::{
    MAX_SCIENCE_CAPTURE_BYTES, MAX_SCIENCE_CAPTURE_CELLS, MAX_SCIENCE_CAPTURE_INPUT,
    MAX_SCIENCE_CAPTURE_TIMES, ScienceCapture, ScienceCaptureOptions,
};
pub mod contour;
mod fiber;
mod legacy;
pub use legacy::{
    LegacyFiber, MAX_LEGACY_CELLS, MAX_LEGACY_DISTANCES, MAX_LEGACY_LINE_BYTES,
    MAX_LEGACY_SHEET_ROW, Observation, SourceTimestamp,
};
mod mapped;
pub use mapped::{
    CategoryCount, CategoryMapping, CategoryReport, ColumnLayout, ColumnMapping, HistogramMapping,
    HistogramRange, HistogramReport, MAX_CATEGORIES, MAX_CATEGORY_BYTES, MAX_CATEGORY_ROWS,
    MAX_HISTOGRAM_BINS, MAX_HISTOGRAM_ROWS, MAX_MAPPED_FIELDS, MAX_SCATTER_POINTS,
    MAX_SCATTER_ROWS, MappedFormat, ScatterAxis, ScatterMapping, ScatterPoint, ScatterReport,
    analyze_mapped, categories_mapped, histogram_mapped, inspect_columns, mapped_extent,
    scatter_mapped,
};
mod plot;
pub use plot::{MAX_VIEW_CELLS, PlotOptions};
pub mod processing;
pub mod processing_capture;
pub mod processing_source;
mod time;
pub use fiber::{Cell, DistanceSeries, Origin, Projection, ProjectionOptions, project_fiber};
pub use time::{TimeAxis, parse_timestamp};

pub const MAX_ROWS: u64 = 10_000_000;
pub const MAX_CHANNELS: usize = 32;
pub const MAX_LINE_BYTES: usize = 16 * 1024;
pub const MAX_BINS: usize = 4096;
pub const MAX_BIN_CELLS: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Io(io::ErrorKind),
    LineLimit,
    RowLimit,
    Utf8,
    Header,
    Columns,
    Number,
    Timestamp,
    Timeline,
    Projection,
    SpatialHeader,
    Window,
    PlotBudget,
    Empty,
    MetricRange,
    Stopped,
    LegacyCrop,
    LegacyUnit,
    LegacyOffset,
    LegacyLineLimit,
    LegacyBudget,
    LegacyMissingRow,
    LegacyLabel,
    LegacyDistance,
    LegacyQuote,
    MappedOptions,
    MappedWidth,
    MappedHeader,
    MappedQuote,
    MappedChanged,
    ScatterOptions,
    ScatterUnderflow,
    ScatterPoints,
    ScatterRows,
    CategoryMapping,
    CategoryRows,
    CategoryLabel,
    CategoryLimit,
    HistogramBounds,
    HistogramEdges,
    HistogramMapping,
    HistogramNumericUnderflow,
    HistogramRows,
    SampleSource,
    SampleToken,
    SampleUnderflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub line: Option<u64>,
    /// One-based field within the physical CSV line.
    pub field: Option<usize>,
}

type DataResult<T> = std::result::Result<T, Error>;

impl Error {
    fn new(kind: ErrorKind, line: Option<u64>, field: Option<usize>) -> Self {
        Self { kind, line, field }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(f, "line {line}")?;
            if let Some(field) = self.field {
                write!(f, ", field {field}")?;
            }
            f.write_str(": ")?;
        }
        let message = match self.kind {
            ErrorKind::Io(kind) => return write!(f, "input read error ({kind:?})"),
            ErrorKind::LineLimit => "CSV record exceeds 16 KiB",
            ErrorKind::RowLimit => "invalid or exceeded CSV row limit",
            ErrorKind::Utf8 => "expected UTF-8",
            ErrorKind::Header => {
                "expected time_s or timestamp and unique name[unit] fields with optional @distance m"
            }
            ErrorKind::Columns => "CSV field count differs from header",
            ErrorKind::Number => "expected finite numeric value",
            ErrorKind::Timestamp => {
                "expected a calendar timestamp with explicit offset; no leap seconds"
            }
            ErrorKind::Projection => {
                "expected increasing finite projection times and valid gap/range settings"
            }
            ErrorKind::SpatialHeader => {
                "expected distinct sensor distances in meters and one shared unit"
            }
            ErrorKind::Timeline => "expected strictly increasing times with finite differences",
            ErrorKind::Window => "expected finite start < end and 1..4096 plot bins",
            ErrorKind::PlotBudget => "plot exceeds 65536 channel/bin cells",
            ErrorKind::Empty => "CSV contains no data rows",
            ErrorKind::MetricRange => "metric calculation exceeds finite f64 range",
            ErrorKind::Stopped => "CSV stream stopped after a read or validation error",
            ErrorKind::LegacyCrop => {
                "expected inclusive source rows 4..16384, at most 256 selected distances"
            }
            ErrorKind::LegacyUnit => "expected explicit recognized unit for legacy readings",
            ErrorKind::LegacyOffset => {
                "expected Z or an explicit offset in the form +HH:MM or -HH:MM"
            }
            ErrorKind::LegacyLineLimit => "legacy CSV record exceeds 256 KiB",
            ErrorKind::LegacyBudget => "legacy crop exceeds 4096 times or 1048576 readings",
            ErrorKind::LegacyMissingRow => "legacy CSV ended before the required sheet row",
            ErrorKind::LegacyLabel => "expected nonempty observation label up to 96 UTF-8 bytes",
            ErrorKind::LegacyDistance => "expected distinct nonnegative distances in meters",
            ErrorKind::LegacyQuote => "invalid single-line CSV quote in legacy worksheet",
            ErrorKind::MappedOptions => {
                "expected explicit delimiter/header, distinct columns, a recognized unit, and a valid time/zone policy"
            }
            ErrorKind::MappedWidth => "mapped input expects 2..64 fields per physical line",
            ErrorKind::MappedHeader => {
                "expected distinct nonempty headers of at most 96 UTF-8 bytes; case-only duplicates are not allowed"
            }
            ErrorKind::MappedQuote => {
                "invalid single-line quoting or control character in mapped input"
            }
            ErrorKind::MappedChanged => "column layout changed; inspect and select columns again",
            ErrorKind::ScatterOptions => {
                "choose distinct X and Y columns and recognized units for both axes"
            }
            ErrorKind::ScatterUnderflow => "nonzero XY coordinate underflows binary64 to zero",
            ErrorKind::ScatterPoints => {
                "XY scatter accepts at most 4096 complete pairs; no partial plot or sampling"
            }
            ErrorKind::CategoryMapping => "choose an existing physical category column",
            ErrorKind::CategoryRows => {
                "category count accepts at most 100000 source data rows; no partial result"
            }
            ErrorKind::CategoryLabel => "nonblank category exceeds 96 UTF-8 bytes; no truncation",
            ErrorKind::CategoryLimit => {
                "category count accepts at most 32 labels; no partial result"
            }
            ErrorKind::HistogramBounds => {
                "histogram needs finite lower < upper bounds and 1..256 bins"
            }
            ErrorKind::HistogramEdges => {
                "histogram bin edges collapse in binary64; choose fewer bins or a wider interval"
            }
            ErrorKind::HistogramMapping => {
                "choose one actual numeric source column and a recognized unit"
            }
            ErrorKind::HistogramNumericUnderflow => {
                "nonzero histogram value underflows binary64 to zero"
            }
            ErrorKind::SampleSource => {
                "invalid exact original sample selection or workbook projection envelope"
            }
            ErrorKind::SampleToken => "selected numeric or time token exceeds its ASCII limits",
            ErrorKind::SampleUnderflow => {
                "nonzero original numeric token underflows binary64 to zero"
            }
            ErrorKind::HistogramRows => {
                "histogram accepts at most 100000 source data rows; no partial result"
            }
            ErrorKind::ScatterRows => {
                "XY scatter accepts at most 100000 source data rows; no partial plot or sampling"
            }
        };
        f.write_str(message)
    }
}

impl StdError for Error {}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub name: String,
    pub unit: String,
    pub distance_m: Option<f64>,
    /// The physical sheet row of a distance channel in a legacy import.
    pub source_row: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row<'a> {
    pub time_s: f64,
    pub values: &'a [Option<f64>],
}

trait GridRows {
    fn channels(&self) -> &[Channel];
    fn time_axis(&self) -> TimeAxis;
    fn next_row(&mut self) -> DataResult<Option<Row<'_>>>;
}

impl<R: BufRead> GridRows for CsvReader<R> {
    fn channels(&self) -> &[Channel] {
        self.channels()
    }
    fn time_axis(&self) -> TimeAxis {
        self.time_axis()
    }
    fn next_row(&mut self) -> DataResult<Option<Row<'_>>> {
        self.next_row()
    }
}

pub struct CsvReader<R> {
    input: R,
    channels: Vec<Channel>,
    time_axis: TimeAxis,
    buf: Vec<u8>,
    values: Vec<Option<f64>>,
    max_rows: u64,
    rows: u64,
    last_time: Option<f64>,
    failed: bool,
}

impl<R: BufRead> CsvReader<R> {
    pub fn new(input: R) -> DataResult<Self> {
        Self::with_row_limit(input, MAX_ROWS)
    }

    pub fn with_row_limit(input: R, max_rows: u64) -> DataResult<Self> {
        if !(1..=MAX_ROWS).contains(&max_rows) {
            return Err(Error::new(ErrorKind::RowLimit, None, None));
        }
        let mut buf = Vec::with_capacity(1024);
        let mut input = input;
        if !record(&mut input, &mut buf, 1)? {
            return Err(Error::new(ErrorKind::Header, Some(1), None));
        }
        let header = utf8(&buf, 1)?;
        let mut fields = header
            .strip_prefix('\u{feff}')
            .unwrap_or(header)
            .split(',')
            .map(str::trim_ascii);
        let time_axis = match fields.next() {
            Some("time_s") => TimeAxis::Seconds,
            Some("timestamp") => TimeAxis::UtcUnixSeconds,
            _ => return Err(Error::new(ErrorKind::Header, Some(1), Some(1))),
        };
        let mut channels = Vec::<Channel>::new();
        for (i, key) in fields.enumerate() {
            let invalid = Error::new(ErrorKind::Header, Some(1), Some(i + 2));
            let (name, tail) = key.split_once('[').ok_or(invalid)?;
            let (unit, suffix) = tail.split_once(']').ok_or(invalid)?;
            let distance_m = if suffix.is_empty() {
                None
            } else {
                let raw = suffix
                    .strip_prefix('@')
                    .and_then(|s| s.strip_suffix('m'))
                    .ok_or(invalid)?;
                let distance = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .ok_or(invalid)?;
                Some(if distance == 0. { 0. } else { distance })
            };
            if i >= MAX_CHANNELS
                || matches!(name, "time_s" | "timestamp")
                || !super::identifier(name)
                || crate::Unit::parse(unit).is_err()
                || channels.iter().any(|ch| ch.name == name)
            {
                return Err(invalid);
            }
            channels.push(Channel {
                name: name.into(),
                unit: unit.into(),
                distance_m,
                source_row: None,
            });
        }
        if channels.is_empty() {
            return Err(Error::new(ErrorKind::Header, Some(1), None));
        }
        let values = vec![None; channels.len()];
        Ok(Self {
            input,
            channels,
            time_axis,
            buf,
            values,
            max_rows,
            rows: 0,
            last_time: None,
            failed: false,
        })
    }

    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    pub fn time_axis(&self) -> TimeAxis {
        self.time_axis
    }

    /// Advancing reuses the same validated record buffer and sample storage.
    /// A failed stream never pretends that its partial prefix is complete.
    pub fn next_row(&mut self) -> DataResult<Option<Row<'_>>> {
        if self.failed {
            return Err(Error::new(ErrorKind::Stopped, None, None));
        }
        match self.read_next(None) {
            Ok(time) => Ok(time.map(|time_s| Row {
                time_s,
                values: &self.values,
            })),
            Err(error) => {
                self.failed = true;
                Err(error)
            }
        }
    }

    fn next_original_sample(
        &mut self,
        column: usize,
    ) -> DataResult<Option<processing_source::OriginalSample>> {
        if self.failed {
            return Err(Error::new(ErrorKind::Stopped, None, None));
        }
        let row = self.rows + 2;
        let mut lexemes = processing_source::Lexemes::default();
        let time = match self.read_next(Some((column, &mut lexemes))) {
            Ok(t) => t,
            Err(e) => {
                self.failed = true;
                return Err(e);
            }
        };
        Ok(time.map(|t| {
            lexemes.point(
                processing::SourceCell { row, column: 1 },
                column,
                t,
                self.values[column - 2],
                match self.time_axis {
                    TimeAxis::Seconds => processing_source::AuthoredAxis::NumericSeconds,
                    TimeAxis::UtcUnixSeconds => {
                        processing_source::AuthoredAxis::TimestampWithOffset
                    }
                },
            )
        }))
    }

    fn read_next(
        &mut self,
        selected: Option<(usize, &mut processing_source::Lexemes)>,
    ) -> DataResult<Option<f64>> {
        let line = self.rows + 2;
        if !record(&mut self.input, &mut self.buf, line)? {
            return Ok(None);
        }
        if self.rows == self.max_rows {
            return Err(Error::new(ErrorKind::RowLimit, Some(line), None));
        }
        let mut fields = utf8(&self.buf, line)?.split(',').map(str::trim_ascii);
        let raw_time = fields.next().unwrap_or_default();
        let time = match self.time_axis {
            TimeAxis::Seconds => {
                if selected.is_some() {
                    processing_source::strict_number(raw_time, line, 1)?
                } else {
                    finite(raw_time, line, 1)?
                }
            }
            TimeAxis::UtcUnixSeconds => time::utc_seconds(raw_time)
                .ok_or_else(|| Error::new(ErrorKind::Timestamp, Some(line), Some(1)))?,
        };
        if self
            .last_time
            .is_some_and(|t| time <= t || !(time - t).is_finite())
        {
            return Err(Error::new(ErrorKind::Timeline, Some(line), Some(1)));
        }
        let selected_col = selected.as_ref().map(|x| x.0);
        let mut selected_cell = "";
        for (i, slot) in self.values.iter_mut().enumerate() {
            let field = i + 2;
            let cell = fields
                .next()
                .ok_or_else(|| Error::new(ErrorKind::Columns, Some(line), Some(field)))?;
            let strict = selected_col == Some(field);
            if strict {
                selected_cell = cell;
            }
            *slot = if cell.is_empty() {
                None
            } else if strict {
                Some(processing_source::strict_number(cell, line, field)?)
            } else {
                Some(finite(cell, line, field)?)
            };
        }
        if fields.next().is_some() {
            return Err(Error::new(
                ErrorKind::Columns,
                Some(line),
                Some(self.values.len() + 2),
            ));
        }
        if let Some((column, out)) = selected {
            out.freeze(raw_time, selected_cell, line, 1, column)?;
        }
        self.rows += 1;
        self.last_time = Some(time);
        Ok(Some(time))
    }
}

fn utf8(buf: &[u8], line: u64) -> DataResult<&str> {
    std::str::from_utf8(buf).map_err(|_| Error::new(ErrorKind::Utf8, Some(line), None))
}

fn finite(value: &str, line: u64, field: usize) -> DataResult<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| Error::new(ErrorKind::Number, Some(line), Some(field)))
}

/// Read at most one bounded record, even when a source has no newline.
fn record(input: &mut impl BufRead, dst: &mut Vec<u8>, line: u64) -> DataResult<bool> {
    record_with_limit(input, dst, line, MAX_LINE_BYTES, ErrorKind::LineLimit)
}

fn record_with_limit(
    input: &mut impl BufRead,
    dst: &mut Vec<u8>,
    line: u64,
    limit: usize,
    kind: ErrorKind,
) -> DataResult<bool> {
    dst.clear();
    loop {
        let chunk = match input.fill_buf() {
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(Error::new(ErrorKind::Io(err.kind()), Some(line), None)),
            Ok(chunk) => chunk,
        };
        if chunk.is_empty() {
            return Ok(!dst.is_empty());
        }
        let newline = chunk.iter().position(|&b| b == b'\n');
        let payload = newline.unwrap_or(chunk.len());
        if payload > limit - dst.len() {
            return Err(Error::new(kind, Some(line), None));
        }
        dst.extend_from_slice(&chunk[..payload]);
        input.consume(payload + usize::from(newline.is_some()));
        if newline.is_some() {
            return Ok(true);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    start_s: f64,
    end_s: f64,
    bins: usize,
}

impl Window {
    pub fn new(start_s: f64, end_s: f64, bins: usize) -> DataResult<Self> {
        if start_s >= end_s || !(end_s - start_s).is_finite() || !(1..=MAX_BINS).contains(&bins) {
            return Err(Error::new(ErrorKind::Window, None, None));
        }
        Ok(Self {
            start_s,
            end_s,
            bins,
        })
    }

    /// Equal bins in time, not by row. Include the exact right endpoint in the last bin.
    fn index(self, t: f64) -> Option<usize> {
        if t < self.start_s || t > self.end_s {
            return None;
        }
        let ratio = (t - self.start_s) / (self.end_s - self.start_s);
        Some(((ratio * self.bins as f64) as usize).min(self.bins - 1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub time_s: f64,
    pub value: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bin {
    pub valid: u64,
    pub missing: u64,
    pub min: Option<Sample>,
    pub max: Option<Sample>,
}

impl Bin {
    fn push(&mut self, sample: Option<Sample>) {
        if let Some(p) = sample {
            self.valid += 1;
            peaks(&mut self.min, &mut self.max, p);
        } else {
            self.missing += 1;
        }
    }
}

fn peaks(min: &mut Option<Sample>, max: &mut Option<Sample>, p: Sample) {
    // Tie-break by keeping the first occurrence and its actual timestamp.
    if min.is_none_or(|v| p.value < v.value) {
        *min = Some(p);
    }
    if max.is_none_or(|v| p.value > v.value) {
        *max = Some(p);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Statistics {
    pub valid: u64,
    pub missing: u64,
    pub min: Option<Sample>,
    pub max: Option<Sample>,
    pub mean: Option<f64>,
    pub population_stddev: Option<f64>,
    /// Trapezoidal integral in channel units times seconds, with no gap bridging.
    pub integral: Option<f64>,
    pub covered_s: f64,
}

#[derive(Default)]
struct Accumulator {
    counts: Bin,
    mean: f64,
    m2: f64,
    last: Option<Sample>,
    integral: f64,
    residual: f64,
    covered_s: f64,
}

impl Accumulator {
    fn push(&mut self, next: Option<Sample>, line: u64, field: usize) -> DataResult<()> {
        self.counts.push(next);
        let Some(p) = next else {
            self.last = None;
            return Ok(());
        };
        let overflow = Error::new(ErrorKind::MetricRange, Some(line), Some(field));
        if self.counts.valid == 1 {
            self.mean = p.value;
        } else {
            let delta = p.value - self.mean;
            self.mean += delta / self.counts.valid as f64;
            self.m2 = delta.mul_add(p.value - self.mean, self.m2);
            if !self.mean.is_finite() || !self.m2.is_finite() {
                return Err(overflow);
            }
        }
        if let Some(last) = self.last {
            let dt = p.time_s - last.time_s;
            let area = dt * (0.5 * last.value + 0.5 * p.value);
            // Kahan summation keeps contributions from short sampling intervals.
            let y = area - self.residual;
            let sum = self.integral + y;
            self.residual = (sum - self.integral) - y;
            self.integral = sum;
            self.covered_s += dt;
            if !sum.is_finite() || !self.residual.is_finite() || !self.covered_s.is_finite() {
                return Err(overflow);
            }
        }
        self.last = Some(p);
        Ok(())
    }

    fn finish(self) -> Statistics {
        let Bin {
            valid,
            missing,
            min,
            max,
        } = self.counts;
        Statistics {
            valid,
            missing,
            min,
            max,
            mean: (valid > 0).then_some(self.mean),
            population_stddev: (valid > 0).then(|| (self.m2.max(0.) / valid as f64).sqrt()),
            integral: (self.covered_s > 0.).then_some(self.integral),
            covered_s: self.covered_s,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub channel: Channel,
    pub statistics: Statistics,
    pub envelope: Vec<Bin>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub rows: u64,
    pub first_time_s: f64,
    pub last_time_s: f64,
    pub time_axis: TimeAxis,
    pub window: Window,
    pub series: Vec<Series>,
}

pub fn analyze(input: impl BufRead, window: Window) -> DataResult<Analysis> {
    analyze_rows(CsvReader::new(input)?, window)
}

fn analyze_rows(mut reader: impl GridRows, window: Window) -> DataResult<Analysis> {
    let channels = reader.channels().to_vec();
    let count = channels.len();
    if count * window.bins > MAX_BIN_CELLS {
        return Err(Error::new(ErrorKind::PlotBudget, None, None));
    }
    let mut envelopes = vec![vec![Bin::default(); window.bins]; count];
    let mut accumulators = (0..count)
        .map(|_| Accumulator::default())
        .collect::<Vec<_>>();
    let mut rows = 0;
    let mut first = None;
    let mut last = 0.;
    while let Some(row) = reader.next_row()? {
        first.get_or_insert(row.time_s);
        last = row.time_s;
        rows += 1;
        let index = window.index(row.time_s);
        for (i, &v) in row.values.iter().enumerate() {
            let point = v.map(|value| Sample {
                time_s: row.time_s,
                value,
            });
            let position = channels[i]
                .source_row
                .map_or((rows + 1, i + 2), |r| (r as u64, rows as usize + 1));
            accumulators[i].push(point, position.0, position.1)?;
            if let Some(bin) = index {
                envelopes[i][bin].push(point);
            }
        }
    }
    Ok(Analysis {
        rows,
        first_time_s: first.ok_or_else(|| Error::new(ErrorKind::Empty, None, None))?,
        last_time_s: last,
        time_axis: reader.time_axis(),
        window,
        series: channels
            .into_iter()
            .zip(accumulators)
            .zip(envelopes)
            .map(|((channel, acc), envelope)| Series {
                channel,
                statistics: acc.finish(),
                envelope,
            })
            .collect(),
    })
}

impl Analysis {
    /// Write a bounded summary and display envelope, not the raw readings.
    pub fn write_json(&self, mut out: impl Write) -> io::Result<()> {
        write!(
            out,
            r#"{{"schema":1,"status":"computed","rows":{},"first_time_s":{},"last_time_s":{},"time_axis":"{}","window":{{"start_s":{},"end_s":{},"bins":{}}},"series":["#,
            self.rows,
            self.first_time_s,
            self.last_time_s,
            self.time_axis.as_str(),
            self.window.start_s,
            self.window.end_s,
            self.window.bins
        )?;
        for (i, series) in self.series.iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            let stats = &series.statistics;
            write!(
                out,
                r#"{{"name":{},"unit":{},"distance_m":{},"statistics":{{"valid":{},"missing":{},"min":"#,
                crate::report::quote(&series.channel.name),
                crate::report::quote(&series.channel.unit),
                series
                    .channel
                    .distance_m
                    .map_or_else(|| "null".to_owned(), |x| x.to_string()),
                stats.valid,
                stats.missing
            )?;
            json_point(&mut out, stats.min)?;
            out.write_all(br#","max":"#)?;
            json_point(&mut out, stats.max)?;
            out.write_all(br#","mean":"#)?;
            json_number(&mut out, stats.mean)?;
            out.write_all(br#","population_stddev":"#)?;
            json_number(&mut out, stats.population_stddev)?;
            out.write_all(br#","integral":"#)?;
            json_number(&mut out, stats.integral)?;
            write!(out, r#","covered_s":{}}},"envelope":["#, stats.covered_s)?;
            for (j, bin) in series.envelope.iter().enumerate() {
                if j != 0 {
                    out.write_all(b",")?;
                }
                write!(
                    out,
                    r#"{{"valid":{},"missing":{},"min":"#,
                    bin.valid, bin.missing
                )?;
                json_point(&mut out, bin.min)?;
                out.write_all(br#","max":"#)?;
                json_point(&mut out, bin.max)?;
                out.write_all(b"}")?;
            }
            out.write_all(b"]}")?;
        }
        out.write_all(b"]}\n")
    }
}

fn json_number(out: &mut impl Write, value: Option<f64>) -> io::Result<()> {
    match value {
        Some(x) => write!(out, "{x}"),
        None => out.write_all(b"null"),
    }
}

fn json_point(out: &mut impl Write, point: Option<Sample>) -> io::Result<()> {
    match point {
        Some(p) => write!(out, r#"{{"time_s":{},"value":{}}}"#, p.time_s, p.value),
        None => out.write_all(b"null"),
    }
}
