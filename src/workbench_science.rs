//! Bounded, read-only native time-series input. Parsing, units, timestamps,
//! missing values and bin membership are all owned by the same data engine
//! as the public `ruat data` command.
#[path = "workbench_legacy_science.rs"]
mod legacy;
use crate::{mapped_cli, report::quote};
use ruat::{
    Result,
    data::{
        Analysis, CategoryMapping, ColumnLayout, ColumnMapping, CsvReader, HistogramMapping,
        HistogramRange, MappedFormat, Sample, ScatterMapping, TimeAxis, Window, analyze,
        analyze_mapped, categories_mapped, histogram_mapped, inspect_columns, mapped_extent,
        scatter_mapped,
    },
};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};

const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_BINS: usize = 256;

fn open_local_csv(path: &Path) -> Result<(File, u64)> {
    open_local_table(path, false)
}

fn open_local_table(path: &Path, mapped: bool) -> Result<(File, u64)> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
        || !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("csv")
                    || mapped
                        && (ext.eq_ignore_ascii_case("tsv") || ext.eq_ignore_ascii_case("txt"))
            })
    {
        return Err(if mapped {
            "choose an absolute local CSV, TSV, or TXT file"
        } else {
            "choose an absolute local CSV file"
        }
        .into());
    }
    #[cfg(windows)]
    {
        use std::{
            os::windows::fs::MetadataExt,
            path::{Component, Prefix},
        };
        if !matches!(path.components().next(), Some(Component::Prefix(root)) if matches!(root.kind(), Prefix::Disk(_)))
        {
            return Err("native CSV preview does not read network or device paths".into());
        }
        for entry in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            let attrs =
                fs::symlink_metadata(entry).map_err(|e| format!("CSV path unavailable: {e}"))?;
            if attrs.file_attributes() & 0x400 != 0 {
                return Err("native CSV preview does not follow redirected paths".into());
            }
        }
    }
    let kind = fs::symlink_metadata(path).map_err(|e| format!("CSV file unavailable: {e}"))?;
    if !kind.is_file() || kind.len() > MAX_FILE {
        return Err("choose a regular CSV file of at most 16 MiB".into());
    }
    let mut open = OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Allow other readers, but not writes or deletion during capture.
        open.share_mode(1);
    }
    let file = open
        .open(path)
        .map_err(|e| format!("CSV could not be opened read-only: {e}"))?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > MAX_FILE {
        return Err("choose a regular CSV file of at most 16 MiB".into());
    }
    Ok((file, info.len()))
}

fn local_csv(path: &Path) -> Result<Vec<u8>> {
    local_table(path, false)
}

fn local_table(path: &Path, mapped: bool) -> Result<Vec<u8>> {
    let (file, bytes) = open_local_table(path, mapped)?;
    let mut bytes = Vec::with_capacity(bytes as usize);
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("native CSV preview exceeds 16 MiB".into());
    }
    Ok(bytes)
}

fn bounds(bytes: &[u8]) -> Result<(f64, f64)> {
    let mut reader = CsvReader::new(bytes).map_err(|err| err.to_string())?;
    let first = reader
        .next_row()
        .map_err(|err| err.to_string())?
        .ok_or("CSV contains no data rows")?
        .time_s;
    let mut last = first;
    while let Some(row) = reader.next_row().map_err(|err| err.to_string())? {
        last = row.time_s;
    }
    Ok(padded_bounds(first, last))
}

fn padded_bounds(first: f64, last: f64) -> (f64, f64) {
    if first == last {
        // The ordinary analysis Window needs a nonzero width. The chart
        // itself displays and labels the single actual timestamp.
        let down = first.next_down();
        let up = last.next_up();
        return (
            if down.is_finite() { down } else { first },
            if up.is_finite() { up } else { last },
        );
    }
    (first, last)
}

// Send IEEE-754 f64 bits as hex, not decimal JSON numbers: WinForms' legacy
// serializer can otherwise pass tiny values through System.Decimal and
// round a real nonzero reading to zero before the plot sees it.
fn bits(out: &mut impl Write, value: f64) -> std::io::Result<()> {
    write!(out, r#""{:016x}""#, value.to_bits())
}

fn optional(out: &mut impl Write, value: Option<f64>) -> std::io::Result<()> {
    match value {
        Some(x) => bits(out, x),
        None => out.write_all(b"null"),
    }
}
fn sample(out: &mut impl Write, value: Option<Sample>) -> std::io::Result<()> {
    if let Some(p) = value {
        out.write_all(b"[")?;
        bits(out, p.time_s)?;
        out.write_all(b",")?;
        bits(out, p.value)?;
        out.write_all(b"]")
    } else {
        out.write_all(b"null")
    }
}

fn write_preview(
    report: &Analysis,
    start: f64,
    end: f64,
    bins: usize,
    auto: bool,
    mapped: Option<(&ColumnMapping, &ColumnLayout)>,
) -> Result<u8> {
    let out = &mut BufWriter::new(std::io::stdout().lock());
    let result = (|| -> std::io::Result<()> {
        write!(
            out,
            r#"{{"schema":1,"operation":"science-data","status":"computed","rows":{},"time_axis":"{}","automatic":{},"bins":{bins},"start":"{:016x}","end":"{:016x}","first":"{:016x}","last":"{:016x}","series":["#,
            report.rows,
            report.time_axis.as_str(),
            auto,
            start.to_bits(),
            end.to_bits(),
            report.first_time_s.to_bits(),
            report.last_time_s.to_bits(),
        )?;
        for (i, series) in report.series.iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            write!(
                out,
                r#"{{"name":{},"unit":{},"valid":{},"missing":{},"distance":"#,
                quote(&series.channel.name),
                quote(&series.channel.unit),
                series.statistics.valid,
                series.statistics.missing,
            )?;
            optional(out, series.channel.distance_m)?;
            out.write_all(br#","mean":"#)?;
            optional(out, series.statistics.mean)?;
            out.write_all(br#","envelope":["#)?;
            for (j, bin) in series.envelope.iter().enumerate() {
                if j != 0 {
                    out.write_all(b",")?;
                }
                write!(out, "[{},{},", bin.valid, bin.missing)?;
                sample(out, bin.min)?;
                out.write_all(b",")?;
                sample(out, bin.max)?;
                out.write_all(b"]")?;
            }
            out.write_all(b"]}")?;
        }
        out.write_all(b"]")?;
        if let Some((map, layout)) = mapped {
            write!(
                out,
                r#","mapping":{{"delimiter":{},"header":{},"columns":{},"time_column":{},"value_column":{},"time_name":{},"value_name":{},"unit":{},"axis":{},"default_offset":{}}}"#,
                quote(map.format().delimiter_name()),
                map.format().has_header(),
                layout.names.len(),
                map.time_column(),
                map.measurement_column(),
                quote(&layout.names[map.time_column() - 1]),
                quote(&layout.names[map.measurement_column() - 1]),
                quote(map.unit()),
                quote(map.time_axis().as_str()),
                map.default_offset().map_or_else(|| "null".into(), quote)
            )?;
        }
        out.write_all(b"}\n")?;
        out.flush()
    })();
    result.map_err(|e| e.to_string())?;
    Ok(0)
}

pub(crate) fn execute_categories(args: &[OsString], native: bool) -> Result<u8> {
    let [file, delimiter, header, column, suffix @ ..] = args else {
        return Err("categories FILE DELIMITER HEADER COLUMN".into());
    };
    let witness = match (native, suffix) {
        (true, [known]) => Some(mapped_cli::text(known)?),
        (false, []) => None,
        _ => return Err("unexpected category column inspection witness or extra argument".into()),
    };
    let format = MappedFormat::parse(mapped_cli::text(delimiter)?, mapped_cli::text(header)?)
        .map_err(|err| err.to_string())?;
    let mapping = CategoryMapping::new(
        format,
        mapped_cli::text(column)?
            .parse()
            .map_err(|_| "invalid physical category column")?,
        witness,
    )
    .map_err(|err| err.to_string())?;
    let (file, _) = open_local_table(Path::new(file), true)?;
    let mut bounded = file.take(MAX_FILE + 1);
    let report =
        categories_mapped(BufReader::new(&mut bounded), &mapping).map_err(|err| err.to_string())?;
    if bounded.limit() == 0 {
        return Err("category source exceeds 16 MiB".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let emit = (|| -> std::io::Result<()> {
        write!(
            out,
            r#"{{"schema":"ruat-categories/1","status":"computed","delimiter":{},"header":{},"width":{},"witness":{},"column":{},"name":{},"rows":{},"missing":{},"counted":{},"order":"first_physical_row","blank":"empty_or_ascii_blank","identity":"exact_utf8","sampled":false,"categories":["#,
            quote(format.delimiter_name()),
            format.has_header(),
            report.layout.names.len(),
            quote(&report.layout.witness),
            report.column,
            quote(&report.layout.names[report.column - 1]),
            report.rows,
            report.missing,
            report.counted(),
        )?;
        for (i, entry) in report.counts.iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            write!(
                out,
                r#"{{"label":{},"count":{},"first_row":{}}}"#,
                quote(&entry.label),
                entry.count,
                entry.first_row
            )?;
        }
        out.write_all(b"]}\n")?;
        out.flush()
    })();
    emit.map_err(|err| err.to_string())?;
    Ok(0)
}

pub(crate) fn execute_histogram(args: &[OsString], native: bool) -> Result<u8> {
    let [
        file,
        delimiter,
        header,
        column,
        unit,
        low,
        high,
        bins,
        suffix @ ..,
    ] = args
    else {
        return Err("histogram FILE DELIMITER HEADER COLUMN UNIT LOW HIGH BINS".into());
    };
    let witness = match (native, suffix) {
        (true, [known]) => Some(mapped_cli::text(known)?),
        (false, []) => None,
        _ => return Err("unexpected histogram column inspection witness or extra argument".into()),
    };
    let format = MappedFormat::parse(mapped_cli::text(delimiter)?, mapped_cli::text(header)?)
        .map_err(|err| err.to_string())?;
    let mapping = HistogramMapping::new(
        format,
        mapped_cli::text(column)?
            .parse()
            .map_err(|_| "invalid physical histogram column")?,
        mapped_cli::text(unit)?,
        witness,
    )
    .map_err(|err| err.to_string())?;
    let range = HistogramRange::from_tokens(
        mapped_cli::text(low)?,
        mapped_cli::text(high)?,
        mapped_cli::text(bins)?
            .parse()
            .map_err(|_| "invalid histogram bin count")?,
    )
    .map_err(|err| err.to_string())?;
    let (file, _) = open_local_table(Path::new(file), true)?;
    let mut bounded = file.take(MAX_FILE + 1);
    let report = histogram_mapped(BufReader::new(&mut bounded), &mapping, &range)
        .map_err(|err| err.to_string())?;
    if bounded.limit() == 0 {
        return Err("histogram source exceeds 16 MiB".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let emit = (|| -> std::io::Result<()> {
        write!(
            out,
            r#"{{"schema":"ruat-histogram/1","status":"computed","delimiter":{},"header":{},"width":{},"witness":{},"column":{},"name":{},"unit":{},"rows":{},"missing":{},"below":{},"above":{},"in_range":{},"bounds_rule":"left_closed_right_open_last_closed","sampled":false,"edges":["#,
            quote(format.delimiter_name()),
            format.has_header(),
            report.layout.names.len(),
            quote(&report.layout.witness),
            report.column,
            quote(&report.name),
            quote(&report.unit),
            report.rows,
            report.missing,
            report.below,
            report.above,
            report.in_range(),
        )?;
        for (i, edge) in report.range.edges().iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            bits(&mut out, *edge)?;
        }
        out.write_all(br#"],"counts":["#)?;
        for (i, count) in report.counts.iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            write!(out, "{count}")?;
        }
        out.write_all(b"]}\n")?;
        out.flush()
    })();
    emit.map_err(|err| err.to_string())?;
    Ok(0)
}

pub(crate) fn execute_scatter(args: &[OsString], native: bool) -> Result<u8> {
    let [file, delimiter, header, x, y, xunit, yunit, suffix @ ..] = args else {
        return Err("scatter FILE DELIMITER HEADER X_COL Y_COL X_UNIT Y_UNIT".into());
    };
    let witness = match (native, suffix) {
        (true, [known]) => Some(mapped_cli::text(known)?),
        (false, []) => None,
        _ => return Err("unexpected XY column inspection witness or extra argument".into()),
    };
    let format = MappedFormat::parse(mapped_cli::text(delimiter)?, mapped_cli::text(header)?)
        .map_err(|err| err.to_string())?;
    let mapping = ScatterMapping::new(
        format,
        mapped_cli::text(x)?
            .parse()
            .map_err(|_| "invalid physical X column")?,
        mapped_cli::text(y)?
            .parse()
            .map_err(|_| "invalid physical Y column")?,
        mapped_cli::text(xunit)?,
        mapped_cli::text(yunit)?,
        witness,
    )
    .map_err(|err| err.to_string())?;
    let (file, _) = open_local_table(Path::new(file), true)?;
    let mut bounded = file.take(MAX_FILE + 1);
    let report =
        scatter_mapped(BufReader::new(&mut bounded), &mapping).map_err(|err| err.to_string())?;
    if bounded.limit() == 0 {
        return Err("XY source exceeds 16 MiB".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let emit = (|| -> std::io::Result<()> {
        write!(
            out,
            r#"{{"schema":"ruat-scatter/1","status":"computed","delimiter":{},"header":{},"width":{},"witness":{},"rows":{},"missing_x_only":{},"missing_y_only":{},"missing_both":{},"complete_pairs":{},"sampled":false,"axes":["#,
            quote(format.delimiter_name()),
            format.has_header(),
            report.layout.names.len(),
            quote(&report.layout.witness),
            report.rows,
            report.missing_x_only,
            report.missing_y_only,
            report.missing_both,
            report.points.len(),
        )?;
        for (i, a) in [&report.x, &report.y].into_iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            write!(
                out,
                r#"{{"column":{},"name":{},"unit":{}}}"#,
                a.column,
                quote(&a.name),
                quote(&a.unit),
            )?;
        }
        out.write_all(br#"],"points":["#)?;
        for (i, p) in report.points.iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            write!(out, "[{},", p.source_row)?;
            bits(&mut out, p.x)?;
            out.write_all(b",")?;
            bits(&mut out, p.y)?;
            out.write_all(b"]")?;
        }
        out.write_all(b"]}\n")?;
        out.flush()
    })();
    emit.map_err(|err| err.to_string())?;
    Ok(0)
}

pub(super) fn execute_legacy_project(action: &str, args: &[OsString]) -> Result<u8> {
    legacy::execute_project(action, args)
}

pub(crate) fn execute_legacy(args: &[OsString]) -> Result<u8> {
    legacy::execute(args)
}

pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let [path, bins, range @ ..] = args else {
        return Err("science-data CSV BINS [START END]".into());
    };
    let bytes = local_csv(Path::new(path))?;
    compute_preview(&bytes, bins, range, false)
}

// WinForms extracts only explicitly selected numeric cells from XLSX, keeping
// their original lexemes. No workbook/package parsing or new analysis path
// lives here; this is the same bounded canonical CSV kernel, via a private pipe.
pub(crate) fn execute_xlsx_projection(args: &[OsString]) -> Result<u8> {
    const MAX_PROJECTION: u64 = 2 * 1024 * 1024;
    let [bins, range @ ..] = args else {
        return Err(
            "science-xlsx-projection BINS [START END] reads a two-column projection from stdin"
                .into(),
        );
    };
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX_PROJECTION + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_PROJECTION {
        return Err("worksheet projection exceeds 2 MiB".into());
    }
    let projected = std::str::from_utf8(&bytes).map_err(|_| "worksheet projection is not UTF-8")?;
    // The managed adapter emits canonical single-record rows. Check that a
    // nonzero cell will not silently become zero during that representation.
    // The actual data/time parser, units, bins and statistics stay shared.
    for (i, row) in projected.lines().skip(1).enumerate() {
        if i >= 4096 {
            return Err("worksheet projection exceeds 4096 data rows".into());
        }
        let (time, reading) = row
            .split_once(',')
            .filter(|(_, r)| !r.contains(','))
            .ok_or("worksheet projection needs one time and one measurement column")?;
        for (field, token) in [(1, time.trim()), (2, reading.trim())] {
            if token.parse::<f64>().is_ok_and(|number| number == 0.)
                && token
                    .split(['e', 'E'])
                    .next()
                    .is_some_and(|m| m.bytes().any(|b| (b'1'..=b'9').contains(&b)))
            {
                return Err(format!(
                    "line {}, field {field}: nonzero worksheet value underflows binary64 to zero",
                    i + 2
                ));
            }
        }
    }
    compute_preview(&bytes, bins, range, true)
}

fn compute_preview(bytes: &[u8], bins: &OsString, range: &[OsString], xlsx: bool) -> Result<u8> {
    if !matches!(range, [] | [_, _]) {
        return Err("give both window limits, or neither to use the data range".into());
    }
    let bins = preview_bins(bins)?;
    let (start, end, date) = if let [a, b] = range {
        let (start, date_a) = crate::data_time(a.to_str().ok_or("invalid window start")?)?;
        let (end, date_b) = crate::data_time(b.to_str().ok_or("invalid window end")?)?;
        (start, end, date_a || date_b)
    } else {
        let (start, end) = bounds(bytes)?;
        (start, end, false)
    };
    let window = Window::new(start, end, bins).map_err(|err| err.to_string())?;
    let report = analyze(bytes, window).map_err(|err| err.to_string())?;
    if xlsx && (report.rows > 4096 || report.series.len() != 1) {
        return Err(
            "worksheet projection must have 1..4096 rows and one measurement column".into(),
        );
    }
    if date && report.time_axis == TimeAxis::Seconds {
        return Err("calendar window requires a timestamp CSV axis".into());
    }
    write_preview(&report, start, end, bins, range.is_empty(), None)
}

fn preview_bins(bins: &OsString) -> Result<usize> {
    bins.to_str()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| (1..=MAX_BINS).contains(n))
        .ok_or_else(|| "native CSV preview expects 1..256 bins".into())
}

pub(crate) fn inspect_mapped(args: &[OsString]) -> Result<u8> {
    let [file, delimiter, header] = args else {
        return Err("science-columns FILE DELIMITER HEADER".into());
    };
    let format = MappedFormat::parse(mapped_cli::text(delimiter)?, mapped_cli::text(header)?)
        .map_err(|err| err.to_string())?;
    let (file, _) = open_local_table(Path::new(file), true)?;
    let layout = inspect_columns(BufReader::new(file), format).map_err(|err| err.to_string())?;
    let out = &mut BufWriter::new(std::io::stdout().lock());
    write!(
        out, r#"{{"schema":1,"operation":"science-columns","status":"inspected","witness":{},"columns":["#,
        quote(&layout.witness)
    ).map_err(|err| err.to_string())?;
    for (i, label) in layout.names.iter().enumerate() {
        if i != 0 {
            out.write_all(b",").map_err(|err| err.to_string())?;
        }
        out.write_all(quote(label).as_bytes())
            .map_err(|err| err.to_string())?;
    }
    out.write_all(b"]}\n")
        .and_then(|()| out.flush())
        .map_err(|err| err.to_string())?;
    Ok(0)
}

fn read_frozen_table() -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("frozen table exceeds 16 MiB".into());
    }
    Ok(bytes)
}

pub(super) fn execute_frozen(args: &[OsString], mapped: bool) -> Result<u8> {
    if mapped {
        return compute_mapped(&read_frozen_table()?, args);
    }
    let [bins, range @ ..] = args else {
        return Err("science-frozen-csv BINS [START END] reads stdin".into());
    };
    compute_preview(&read_frozen_table()?, bins, range, false)
}

pub(crate) fn execute_mapped(args: &[OsString]) -> Result<u8> {
    let [file, tail @ ..] = args else {
        return Err("science-mapped FILE DELIMITER HEADER TIME_COL VALUE_COL UNIT AXIS ZONE WITNESS BINS [START END]".into());
    };
    compute_mapped(&local_table(Path::new(file), true)?, tail)
}

fn compute_mapped(bytes: &[u8], args: &[OsString]) -> Result<u8> {
    let [
        delimiter,
        header,
        time,
        value,
        unit,
        axis,
        zone,
        witness,
        bins,
        range @ ..,
    ] = args
    else {
        return Err("science-mapped FILE DELIMITER HEADER TIME_COL VALUE_COL UNIT AXIS ZONE WITNESS BINS [START END]".into());
    };
    let params = [delimiter, header, time, value, unit, axis, zone].map(OsString::clone);
    let mapping = mapped_cli::spec(&params, Some(mapped_cli::text(witness)?))?;
    let bins = preview_bins(bins)?;
    if !matches!(range, [] | [_, _]) {
        return Err("give both window limits, or neither to use the data range".into());
    }
    let (start, end) = if let [a, b] = range {
        let (start, date_a) = crate::data_time(mapped_cli::text(a)?)?;
        let (end, date_b) = crate::data_time(mapped_cli::text(b)?)?;
        if (date_a || date_b) && mapping.time_axis() == TimeAxis::Seconds {
            return Err("calendar window requires a timestamp CSV axis".into());
        }
        (start, end)
    } else {
        let (lo, hi) = mapped_extent(bytes, &mapping).map_err(|err| err.to_string())?;
        padded_bounds(lo, hi)
    };
    let window = Window::new(start, end, bins).map_err(|err| err.to_string())?;
    let (report, layout) =
        analyze_mapped(bytes, window, &mapping).map_err(|err| err.to_string())?;
    write_preview(
        &report,
        start,
        end,
        bins,
        range.is_empty(),
        Some((&mapping, &layout)),
    )
}
