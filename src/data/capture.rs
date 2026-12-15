//! A bounded, path-free capture of the original legacy-fiber CSV selection.
//!
//! A capture keeps physical rows 1..=3 (including the otherwise ignored A1,
//! A2 and A3 cells) and one inclusive selection of data rows. No data bytes
//! from any other physical row are retained. The two byte sequences preserve
//! BOM, CRLF and the final line terminator, if present. They are not a full
//! source file or a signed, reviewed or independently authenticated record.
use super::{
    LegacyFiber, MAX_LEGACY_DISTANCES, MAX_LEGACY_SHEET_ROW, Projection, ProjectionOptions,
    parse_timestamp,
};
use crate::Result;
use std::io::{Cursor, Read};

const HEADER: &str = "ruat-science-capture 1";
const MAX_FRAME_OVERHEAD: usize = 512;
const MAX_UNIT_BYTES: usize = 96;

/// Maximum size of the original input accepted by [ScienceCapture::capture].
pub const MAX_SCIENCE_CAPTURE_INPUT: usize = 16 * 1024 * 1024;
/// Combined budget for retained header and selection bytes (excludes framing).
pub const MAX_SCIENCE_CAPTURE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_SCIENCE_CAPTURE_TIMES: usize = 512;
pub const MAX_SCIENCE_CAPTURE_CELLS: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScienceCaptureOptions<'a> {
    /// Inclusive, original one-based physical row numbers (data begins at 4).
    pub first_row: usize,
    pub last_row: usize,
    /// Used only where the original clock has no suffix. With None, require a
    /// supplied offset on each clock. No local timezone is inferred.
    pub default_offset: Option<&'a str>,
    pub unit: &'a str,
    pub projection: ProjectionOptions,
}

#[derive(Debug)]
pub struct ScienceCapture {
    first_row: usize,
    last_row: usize,
    default_offset: Option<String>,
    unit: String,
    projection: ProjectionOptions,
    headers: Vec<u8>,
    selected: Vec<u8>,
}

impl ScienceCapture {
    /// Freeze and validate the byte scope from one caller-supplied input image.
    /// The parser for this format counts physical LF lines (CRLF is preserved).
    /// Excluded rows are not decoded, passed to the kernel, or copied.
    pub fn capture(source: &[u8], options: ScienceCaptureOptions<'_>) -> Result<Self> {
        if source.len() > MAX_SCIENCE_CAPTURE_INPUT {
            return Err("P_SCIENCE_LIMIT source exceeds 16 MiB".into());
        }
        validate_options(options)?;
        let mut lines = source.split_inclusive(|&b| b == b'\n');
        let mut header_end = 0;
        for _ in 0..3 {
            let line = lines
                .next()
                .filter(|line| line.ends_with(b"\n"))
                .ok_or("P_SCIENCE_ROWS expected three complete physical header lines")?;
            header_end += line.len();
        }
        if header_end >= MAX_SCIENCE_CAPTURE_BYTES {
            return Err("P_SCIENCE_LIMIT retained bytes exceed 2 MiB".into());
        }
        let mut start = header_end;
        for _ in 4..options.first_row {
            start += lines
                .next()
                .ok_or("P_SCIENCE_ROWS missing physical row before selection")?
                .len();
        }
        let mut end = start;
        for _ in options.first_row..=options.last_row {
            end += lines
                .next()
                .ok_or("P_SCIENCE_ROWS missing physical row in selection")?
                .len();
        }
        Self::checked(options, &source[..header_end], &source[start..end])
    }

    /// Open a self-contained capture and validate it through the same legacy
    /// scanner and projection. No original path or companion file is read.
    pub fn decode(mut raw: &[u8]) -> Result<Self> {
        if raw.len() > MAX_SCIENCE_CAPTURE_BYTES + MAX_FRAME_OVERHEAD {
            return Err("P_SCIENCE_LIMIT capture frame exceeds its byte budget".into());
        }
        if frame_line(&mut raw)? != HEADER {
            return Err("P_SCIENCE_VERSION expected ruat-science-capture 1".into());
        }
        let rows = value(&mut raw, "rows ")?;
        let (first, last) = rows.split_once(' ').ok_or("P_SCIENCE_FRAME invalid rows")?;
        let zone = value(&mut raw, "zone ")?;
        let unit = value(&mut raw, "unit ")?;
        let gap = value(&mut raw, "gap ")?;
        let range = value(&mut raw, "range ")?;
        let range = if range == "-" {
            None
        } else {
            let (lo, hi) = range
                .split_once(' ')
                .ok_or("P_SCIENCE_FRAME invalid range")?;
            Some((number(lo)?, number(hi)?))
        };
        let options = ScienceCaptureOptions {
            first_row: decimal(first)?,
            last_row: decimal(last)?,
            default_offset: (zone != "source").then_some(zone),
            unit,
            projection: ProjectionOptions {
                max_gap_s: if gap == "-" { None } else { Some(number(gap)?) },
                accepted_range: range,
            },
        };
        validate_options(options)?;
        let headers = decimal(value(&mut raw, "headers ")?)?;
        let selected = decimal(value(&mut raw, "selected ")?)?;
        check_lengths(headers, selected)?;
        if !frame_line(&mut raw)?.is_empty() || raw.len() != headers + selected {
            return Err("P_SCIENCE_FRAME missing payload separator or wrong payload length".into());
        }
        let (headers, selected) = raw.split_at(headers);
        Self::checked(options, headers, selected)
    }

    /// Canonical frame followed by the exact retained bytes.
    pub fn encode(&self) -> Vec<u8> {
        let gap = self.projection.max_gap_s.map_or_else(|| "-".into(), bits);
        let range = self.projection.accepted_range.map_or_else(
            || "-".into(),
            |(lo, hi)| format!("{} {}", bits(lo), bits(hi)),
        );
        let mut out = format!(
            "{HEADER}\nrows {} {}\nzone {}\nunit {}\ngap {gap}\nrange {range}\nheaders {}\nselected {}\n\n",
            self.first_row,
            self.last_row,
            self.default_offset.as_deref().unwrap_or("source"),
            self.unit,
            self.headers.len(),
            self.selected.len(),
        )
        .into_bytes();
        out.extend_from_slice(&self.headers);
        out.extend_from_slice(&self.selected);
        out
    }

    pub fn options(&self) -> ScienceCaptureOptions<'_> {
        ScienceCaptureOptions {
            first_row: self.first_row,
            last_row: self.last_row,
            default_offset: self.default_offset.as_deref(),
            unit: &self.unit,
            projection: self.projection,
        }
    }

    pub fn header_bytes(&self) -> &[u8] {
        &self.headers
    }

    pub fn selected_bytes(&self) -> &[u8] {
        &self.selected
    }

    /// Recompute using only the retained bytes, with canonical rows and the
    /// original observation grid. No synthetic depths, times or observations.
    pub fn replay(&self) -> Result<(LegacyFiber, Projection)> {
        project(self.options(), &self.headers, &self.selected)
    }

    fn checked(
        options: ScienceCaptureOptions<'_>,
        headers: &[u8],
        selected: &[u8],
    ) -> Result<Self> {
        project(options, headers, selected)?;
        Ok(Self {
            first_row: options.first_row,
            last_row: options.last_row,
            default_offset: options.default_offset.map(str::to_owned),
            unit: options.unit.to_owned(),
            projection: options.projection,
            headers: headers.to_vec(),
            selected: selected.to_vec(),
        })
    }
}

fn validate_options(o: ScienceCaptureOptions<'_>) -> Result<()> {
    if o.first_row < 4
        || o.first_row > o.last_row
        || o.last_row > MAX_LEGACY_SHEET_ROW
        || o.last_row - o.first_row >= MAX_LEGACY_DISTANCES
    {
        return Err("P_SCIENCE_ROWS invalid physical row range".into());
    }
    if o.unit.is_empty()
        || o.unit.len() > MAX_UNIT_BYTES
        || o.unit.trim() != o.unit
        || o.unit.chars().any(char::is_control)
        || crate::Unit::parse(o.unit).is_err()
    {
        return Err("P_SCIENCE_UNIT invalid explicit unit".into());
    }
    if o.default_offset.is_some_and(|z| {
        !matches!(z.len(), 1 | 6) || parse_timestamp(&format!("2000-01-01T00:00:00{z}")).is_err()
    }) {
        return Err("P_SCIENCE_OFFSET invalid explicit default offset".into());
    }
    if o.projection
        .max_gap_s
        .is_some_and(|g| !g.is_finite() || g <= 0.)
        || o.projection
            .accepted_range
            .is_some_and(|(lo, hi)| !lo.is_finite() || !hi.is_finite() || lo > hi)
    {
        return Err("P_SCIENCE_OPTIONS invalid projection options".into());
    }
    Ok(())
}

fn check_lengths(a: usize, b: usize) -> Result<()> {
    if a == 0 || b == 0 {
        return Err("P_SCIENCE_FRAME missing retained byte segment".into());
    }
    if a.checked_add(b)
        .is_none_or(|n| n > MAX_SCIENCE_CAPTURE_BYTES)
    {
        return Err("P_SCIENCE_LIMIT retained bytes exceed 2 MiB".into());
    }
    Ok(())
}

fn project(
    o: ScienceCaptureOptions<'_>,
    headers: &[u8],
    selected: &[u8],
) -> Result<(LegacyFiber, Projection)> {
    check_lengths(headers.len(), selected.len())?;
    let nl = |b: &u8| *b == b'\n';
    let mut heads = headers.split_inclusive(nl);
    let first = heads.next().ok_or("P_SCIENCE_ROWS missing header")?;
    if !headers.ends_with(b"\n") || heads.count() != 2 {
        return Err("P_SCIENCE_ROWS expected exactly three complete header rows".into());
    }
    let rows = o.last_row - o.first_row + 1;
    if selected.split_inclusive(nl).count() != rows {
        return Err("P_SCIENCE_ROWS retained selection row count does not match header".into());
    }
    for bytes in [headers, selected] {
        if bytes.contains(&0) || std::str::from_utf8(bytes).is_err() {
            return Err("P_SCIENCE_TEXT retained source must be UTF-8 without NUL".into());
        }
    }
    // The first row has A1 then one field per observation. For early resource
    // checks count only unquoted separators; syntax (including quotes in
    // dates/readings) is validated independently by LegacyFiber::read.
    let mut quoted = false;
    let mut times = 0;
    for &b in first {
        match b {
            b'"' => quoted = !quoted,
            b',' if !quoted => times += 1,
            _ => {}
        }
    }
    if times == 0 || times > MAX_SCIENCE_CAPTURE_TIMES || rows * times > MAX_SCIENCE_CAPTURE_CELLS {
        return Err("P_SCIENCE_LIMIT expected 1..=512 observations and at most 32768 cells".into());
    }

    // These LF placeholders are on the parser input only. The legacy kernel
    // skips them without decoding and assigns the retained rows their exact
    // original sheet numbers. Neither placeholders nor excluded data are saved.
    let skipped = vec![b'\n'; o.first_row - 4];
    let input = Cursor::new(headers)
        .chain(Cursor::new(skipped.as_slice()))
        .chain(Cursor::new(selected));
    let fiber = LegacyFiber::read(input, o.first_row, o.last_row, o.default_offset, o.unit)
        .map_err(|e| format!("P_SCIENCE_DATA {e}"))?;
    if fiber.observations().len() != times || fiber.channels().len() != rows {
        return Err("P_SCIENCE_DATA legacy dimensions differ from capture".into());
    }
    let grid = fiber
        .project(None, o.projection)
        .map_err(|e| format!("P_SCIENCE_DATA {e}"))?;
    Ok((fiber, grid))
}

fn frame_line<'a>(raw: &mut &'a [u8]) -> Result<&'a str> {
    let end = raw
        .iter()
        .take(128)
        .position(|&b| b == b'\n')
        .ok_or("P_SCIENCE_FRAME missing or oversized header line")?;
    let line = std::str::from_utf8(&raw[..end]).map_err(|_| "P_SCIENCE_FRAME expected UTF-8")?;
    *raw = &raw[end + 1..];
    Ok(line)
}

fn value<'a>(raw: &mut &'a [u8], key: &str) -> Result<&'a str> {
    frame_line(raw)?
        .strip_prefix(key)
        .ok_or_else(|| format!("P_SCIENCE_FRAME expected {key:?}"))
}

fn decimal(s: &str) -> Result<usize> {
    if s.is_empty()
        || s.len() > 8
        || s.len() > 1 && s.starts_with('0')
        || !s.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("P_SCIENCE_FRAME expected canonical decimal count".into());
    }
    s.parse()
        .map_err(|_| "P_SCIENCE_FRAME invalid count".into())
}

fn bits(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

fn number(s: &str) -> Result<f64> {
    if s.len() != 16
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("P_SCIENCE_FRAME expected 16 lowercase binary64 hex digits".into());
    }
    let hex = u64::from_str_radix(s, 16).map_err(|_| "P_SCIENCE_FRAME invalid number")?;
    let result = f64::from_bits(hex);
    if !result.is_finite() {
        return Err("P_SCIENCE_OPTIONS non-finite option".into());
    }
    Ok(result)
}
