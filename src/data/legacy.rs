//! Bounded adapter for the legacy, distance-major optical-fiber worksheet CSV.
//! Formula evaluation, XLSX, locale inference and automatic row rejection are
//! deliberately outside this format.
use super::{
    Analysis, Channel, DataResult, Error, ErrorKind, GridRows, MAX_BINS, Projection,
    ProjectionOptions, Row, TimeAxis, Window, analyze_rows, fiber::project_rows, parse_timestamp,
    record_with_limit, utf8,
};
use std::{borrow::Cow, io::BufRead};

pub const MAX_LEGACY_LINE_BYTES: usize = 256 * 1024;
pub const MAX_LEGACY_SHEET_ROW: usize = 16_384;
pub const MAX_LEGACY_DISTANCES: usize = 256;
/// Numeric cells buffered to transpose the selected distances, at most 16 MiB
/// for Option<f64> on the tested 64-bit target (plus metadata and scratch).
pub const MAX_LEGACY_CELLS: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub label: String,
    pub time_s: f64,
}

/// Authored timestamp fields and the timezone the validated scanner used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTimestamp {
    pub date: String,
    pub clock: String,
    pub offset: String,
    pub used_default_offset: bool,
}

/// Owned, bounded snapshot of the selected source rows only.
pub struct LegacyFiber {
    times: Vec<f64>,
    observations: Vec<Observation>,
    timestamp_sources: Vec<SourceTimestamp>,
    channels: Vec<Channel>,
    readings: Vec<Vec<Option<f64>>>,
}

impl LegacyFiber {
    /// The inclusive crop is in one-based physical CSV rows (first data row 4).
    /// Header A cells are ignored. B+ are labels, dates, and times respectively.
    /// A timezone supplied here is used only for timestamps without their own
    /// offset. Distances are in meters; sample units are explicitly supplied.
    pub fn read(
        mut input: impl BufRead,
        first_row: usize,
        last_row: usize,
        offset: Option<&str>,
        unit: &str,
    ) -> DataResult<Self> {
        if first_row < 4
            || first_row > last_row
            || last_row > MAX_LEGACY_SHEET_ROW
            || last_row - first_row >= MAX_LEGACY_DISTANCES
        {
            return Err(Error::new(ErrorKind::LegacyCrop, None, None));
        }
        if crate::Unit::parse(unit).is_err() {
            return Err(Error::new(ErrorKind::LegacyUnit, None, None));
        }
        if offset.is_some_and(|s| {
            s.len() != 1 && s.len() != 6
                || parse_timestamp(&format!("2000-01-01T00:00:00{s}")).is_err()
        }) {
            return Err(Error::new(ErrorKind::LegacyOffset, None, None));
        }
        let distance_count = last_row - first_row + 1;
        let mut scratch = Vec::with_capacity(8192);
        fetch(&mut input, &mut scratch, 1)?;
        let first = utf8(&scratch, 1)?;
        let labels = fields(first.strip_prefix('\u{feff}').unwrap_or(first), 1)?;
        let observations_count = labels.len().saturating_sub(1);
        if observations_count == 0 {
            return Err(Error::new(ErrorKind::Columns, Some(1), Some(2)));
        }
        if distance_count > MAX_LEGACY_CELLS / observations_count {
            return Err(Error::new(ErrorKind::LegacyBudget, None, None));
        }
        let labels = labels
            .into_iter()
            .skip(1)
            .enumerate()
            .map(|(i, label)| {
                let label = label.trim();
                if label.is_empty() || label.len() > 96 {
                    return Err(Error::new(ErrorKind::LegacyLabel, Some(1), Some(i + 2)));
                }
                Ok(label.to_owned())
            })
            .collect::<DataResult<Vec<_>>>()?;
        fetch(&mut input, &mut scratch, 2)?;
        let dates = fields(utf8(&scratch, 2)?, 2)?;
        matching_width(&dates, observations_count + 1, 2)?;
        let dates = dates
            .iter()
            .skip(1)
            .enumerate()
            .map(|(i, date)| {
                let original = date.trim();
                date_ymd(original)
                    .filter(|s| parse_timestamp(&format!("{}T00:00:00Z", s)).is_ok())
                    .map(|normalized| (original.to_owned(), normalized))
                    .ok_or_else(|| Error::new(ErrorKind::Timestamp, Some(2), Some(i + 2)))
            })
            .collect::<DataResult<Vec<_>>>()?;
        fetch(&mut input, &mut scratch, 3)?;
        let time_cells = fields(utf8(&scratch, 3)?, 3)?;
        matching_width(&time_cells, observations_count + 1, 3)?;
        let mut times = Vec::with_capacity(observations_count);
        let mut timestamp_sources = Vec::with_capacity(observations_count);
        for (i, ((original, normalized), time)) in
            dates.into_iter().zip(time_cells.iter().skip(1)).enumerate()
        {
            let clock = time.trim();
            let (t, offset, used_default_offset) = timestamp(&normalized, clock, offset)
                .ok_or_else(|| Error::new(ErrorKind::Timestamp, Some(3), Some(i + 2)))?;
            if times.last().is_some_and(|&previous| previous >= t) {
                return Err(Error::new(ErrorKind::Timeline, Some(3), Some(i + 2)));
            }
            times.push(t);
            timestamp_sources.push(SourceTimestamp {
                date: original,
                clock: clock.into(),
                offset: offset.into(),
                used_default_offset,
            });
        }
        let observations = labels
            .into_iter()
            .zip(&times)
            .map(|(label, &time_s)| Observation { label, time_s })
            .collect();
        let mut channels = Vec::with_capacity(distance_count);
        let mut readings = Vec::with_capacity(distance_count);
        for line in 4..=last_row {
            fetch(&mut input, &mut scratch, line as u64)?;
            if line < first_row {
                continue;
            }
            let row = fields(utf8(&scratch, line as u64)?, line as u64)?;
            matching_width(&row, observations_count + 1, line as u64)?;
            let distance = super::finite(row[0].trim(), line as u64, 1)?;
            if distance < 0.
                || channels
                    .iter()
                    .any(|ch: &Channel| ch.distance_m == Some(distance))
            {
                return Err(Error::new(
                    ErrorKind::LegacyDistance,
                    Some(line as u64),
                    Some(1),
                ));
            }
            channels.push(Channel {
                name: format!("R{line}"),
                unit: unit.into(),
                distance_m: Some(if distance == 0. { 0. } else { distance }),
                source_row: Some(line),
            });
            let values = row
                .iter()
                .skip(1)
                .enumerate()
                .map(|(i, s)| {
                    let s = s.trim();
                    if s.is_empty() {
                        Ok(None)
                    } else {
                        super::finite(s, line as u64, i + 2).map(Some)
                    }
                })
                .collect::<DataResult<Vec<_>>>()?;
            readings.push(values);
        }
        Ok(Self {
            times,
            observations,
            timestamp_sources,
            channels,
            readings,
        })
    }

    pub fn observations(&self) -> &[Observation] {
        &self.observations
    }

    pub fn timestamp_sources(&self) -> &[SourceTimestamp] {
        &self.timestamp_sources
    }

    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    pub fn readings(&self, sensor_index: usize) -> Option<&[Option<f64>]> {
        self.readings.get(sensor_index).map(Vec::as_slice)
    }

    pub fn project(
        &self,
        times: Option<&[f64]>,
        options: ProjectionOptions,
    ) -> DataResult<Projection> {
        project_rows(self.cursor(), times.unwrap_or(&self.times), options)
    }

    pub fn analyze(&self, window: Window) -> DataResult<Analysis> {
        analyze_rows(self.cursor(), window)
    }

    fn cursor(&self) -> LegacyRows<'_> {
        LegacyRows {
            fiber: self,
            next: 0,
            values: vec![None; self.channels.len()],
        }
    }
}

struct LegacyRows<'a> {
    fiber: &'a LegacyFiber,
    next: usize,
    values: Vec<Option<f64>>,
}

impl GridRows for LegacyRows<'_> {
    fn channels(&self) -> &[Channel] {
        &self.fiber.channels
    }
    fn time_axis(&self) -> TimeAxis {
        TimeAxis::UtcUnixSeconds
    }
    fn next_row(&mut self) -> DataResult<Option<Row<'_>>> {
        let Some(&time_s) = self.fiber.times.get(self.next) else {
            return Ok(None);
        };
        for (dst, sensor) in self.values.iter_mut().zip(&self.fiber.readings) {
            *dst = sensor[self.next];
        }
        self.next += 1;
        Ok(Some(Row {
            time_s,
            values: &self.values,
        }))
    }
}

fn fetch(input: &mut impl BufRead, record: &mut Vec<u8>, line: u64) -> DataResult<()> {
    if record_with_limit(
        input,
        record,
        line,
        MAX_LEGACY_LINE_BYTES,
        ErrorKind::LegacyLineLimit,
    )? {
        Ok(())
    } else {
        Err(Error::new(ErrorKind::LegacyMissingRow, Some(line), None))
    }
}

fn matching_width(row: &[Cow<'_, str>], expected: usize, line: u64) -> DataResult<()> {
    if expected != row.len() {
        return Err(Error::new(
            ErrorKind::Columns,
            Some(line),
            Some(expected.min(row.len()) + 1),
        ));
    }
    Ok(())
}

/// Single physical line. Accept normal Excel-style quotes and doubled quotes;
/// embedded record newlines would make sheet-row selection ambiguous.
pub(super) fn fields(line: &str, number: u64) -> DataResult<Vec<Cow<'_, str>>> {
    let mut row = Vec::new();
    let mut rest = line.strip_suffix('\r').unwrap_or(line);
    loop {
        let col = row.len() + 1;
        if col > MAX_BINS + 1 {
            return Err(Error::new(ErrorKind::LegacyBudget, Some(number), Some(col)));
        }
        let invalid = Error::new(ErrorKind::LegacyQuote, Some(number), Some(col));
        if let Some(mut quoted) = rest.strip_prefix('"') {
            let mut escaped = None::<String>;
            rest = loop {
                let (before, after) = quoted.split_once('"').ok_or(invalid)?;
                if let Some(more) = after.strip_prefix('"') {
                    let text = escaped.get_or_insert_with(String::new);
                    text.push_str(before);
                    text.push('"');
                    quoted = more;
                } else {
                    row.push(if let Some(mut text) = escaped {
                        text.push_str(before);
                        Cow::Owned(text)
                    } else {
                        Cow::Borrowed(before)
                    });
                    break after;
                }
            };
            if rest.is_empty() {
                break;
            }
            rest = rest.strip_prefix(',').ok_or(invalid)?;
        } else if let Some((value, after)) = rest.split_once(',') {
            if value.contains('"') {
                return Err(invalid);
            }
            row.push(Cow::Borrowed(value));
            rest = after;
        } else {
            if rest.contains('"') {
                return Err(invalid);
            }
            row.push(Cow::Borrowed(rest));
            break;
        }
    }
    Ok(row)
}

fn date_ymd(date: &str) -> Option<String> {
    let delimiter = if date.contains('/') { '/' } else { '-' };
    let mut parts = date.split(delimiter);
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some()
        || year.len() != 4
        || !(1..=2).contains(&month.len())
        || !(1..=2).contains(&day.len())
        || ![year, month, day]
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(format!("{year}-{month:0>2}-{day:0>2}"))
}

fn timestamp<'a>(
    date: &str,
    cell: &'a str,
    default_zone: Option<&'a str>,
) -> Option<(f64, &'a str, bool)> {
    if !cell.is_ascii() || cell.len() > 22 {
        return None;
    }
    let (clock, offset, from_default) = if let Some(clock) = cell.strip_suffix('Z') {
        (clock, "Z", false)
    } else if let Some(i) = cell.len().checked_sub(6)
        && matches!(cell.as_bytes()[i], b'+' | b'-')
    {
        let (clock, zone) = cell.split_at(i);
        (clock, zone, false)
    } else {
        (cell, default_zone?, true)
    };
    let (hour, tail) = clock.split_once(':')?;
    if !(1..=2).contains(&hour.len()) || !hour.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let instant = parse_timestamp(&format!("{date}T{hour:0>2}:{tail}{offset}")).ok()?;
    Some((instant, offset, from_default))
}
