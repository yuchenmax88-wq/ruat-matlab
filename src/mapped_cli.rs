use ruat::{
    Result,
    data::{ColumnMapping, MappedFormat, TimeAxis, Window, analyze_mapped},
};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{BufReader, BufWriter, Write},
    path::Path,
};

pub(crate) fn text(value: &OsStr) -> Result<&str> {
    value
        .to_str()
        .ok_or_else(|| "expected UTF-8 mapping option".into())
}

pub(crate) fn spec(args: &[OsString], witness: Option<&str>) -> Result<ColumnMapping> {
    let [delim, header, time_col, value_col, unit, axis, zone] = args else {
        return Err("expected delimiter, header policy, time column, measurement column, unit, axis, and zone".into());
    };
    let format = MappedFormat::parse(text(delim)?, text(header)?).map_err(|err| err.to_string())?;
    let time_col = text(time_col)?.parse().map_err(|_| "invalid time column")?;
    let value_col = text(value_col)?
        .parse()
        .map_err(|_| "invalid measurement column")?;
    ColumnMapping::new(
        format,
        time_col,
        value_col,
        text(unit)?,
        text(axis)?,
        text(zone)?,
        witness,
    )
    .map_err(|err| err.to_string())
}

pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let [path, args @ .., start, end, bins] = args else {
        return Err(
            "data-mapped FILE DELIMITER HEADER TIME_COL VALUE_COL UNIT AXIS ZONE START END BINS"
                .into(),
        );
    };
    let mapping = spec(args, None)?;
    let (start, start_date) = crate::data_time(text(start)?)?;
    let (end, end_date) = crate::data_time(text(end)?)?;
    if (start_date || end_date) && mapping.time_axis() == TimeAxis::Seconds {
        return Err("calendar window requires a timestamp CSV axis".into());
    }
    let bins = text(bins)?.parse().map_err(|_| "invalid bin count")?;
    let window = Window::new(start, end, bins).map_err(|err| err.to_string())?;
    let source = Path::new(path);
    let file = File::open(source).map_err(|err| format!("{}: {err}", source.display()))?;
    let (report, _) =
        analyze_mapped(BufReader::new(file), window, &mapping).map_err(|err| err.to_string())?;
    let mut out = BufWriter::new(std::io::stdout().lock());
    report
        .write_json(&mut out)
        .and_then(|()| out.flush())
        .map_err(|err| err.to_string())?;
    Ok(0)
}
