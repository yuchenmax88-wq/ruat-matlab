//! Bounded projection of a distance/time measurement grid.
//! A projection never replaces or rewrites the source measurements.
use super::{CsvReader, DataResult, Error, ErrorKind, MAX_BIN_CELLS, MAX_BINS, Sample, TimeAxis};
use std::io::{self, BufRead, Write};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProjectionOptions {
    /// With None, no interpolation. Otherwise require observed neighbors no
    /// farther apart than this interval in seconds. Never extrapolate.
    pub max_gap_s: Option<f64>,
    /// Inclusive bounds in the declared channel unit. Outliers remain visible
    /// with their original value and are barriers to interpolation.
    pub accepted_range: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    Observed,
    Suspect,
    Missing,
    Unsampled,
    Linear { left_s: f64, right_s: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub original: Option<f64>,
    pub value: Option<f64>,
    pub origin: Origin,
    /// True if the timestamp was a raw row, even if this field was empty.
    pub has_source_row: bool,
}

impl Cell {
    fn blank(has_source_row: bool) -> Self {
        Self {
            original: None,
            value: None,
            origin: if has_source_row {
                Origin::Missing
            } else {
                Origin::Unsampled
            },
            has_source_row,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DistanceSeries {
    pub name: String,
    pub distance_m: f64,
    pub source_row: Option<usize>,
    pub unit: String,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Projection {
    pub time_axis: TimeAxis,
    pub times_s: Vec<f64>,
    pub series: Vec<DistanceSeries>,
}

#[derive(Default)]
struct Cursor {
    next_query: usize,
    left: Option<Sample>,
}

/// Project explicit requested instants, in order, without retaining the input
/// grid. Require distinct distances and one identical unit, with no guessing
/// or implicit conversion. Output series are ordered by distance.
pub fn project_fiber(
    input: impl BufRead,
    times_s: &[f64],
    options: ProjectionOptions,
) -> DataResult<Projection> {
    project_rows(CsvReader::new(input)?, times_s, options)
}

pub(super) fn project_rows(
    mut reader: impl super::GridRows,
    times_s: &[f64],
    options: ProjectionOptions,
) -> DataResult<Projection> {
    if !(1..=MAX_BINS).contains(&times_s.len())
        || times_s.iter().any(|t| !t.is_finite())
        || times_s.windows(2).any(|pair| pair[0] >= pair[1])
        || options.max_gap_s.is_some_and(|t| !t.is_finite() || t <= 0.)
        || options
            .accepted_range
            .is_some_and(|(lo, hi)| !lo.is_finite() || !hi.is_finite() || lo > hi)
    {
        return Err(Error::new(ErrorKind::Projection, None, None));
    }
    if reader.channels().len() * times_s.len() > MAX_BIN_CELLS {
        return Err(Error::new(ErrorKind::PlotBudget, None, None));
    }
    let unit = &reader.channels()[0].unit;
    let mut plan = reader
        .channels()
        .iter()
        .enumerate()
        .map(|(i, ch)| {
            let d = ch
                .distance_m
                .filter(|_| &ch.unit == unit)
                .ok_or_else(|| Error::new(ErrorKind::SpatialHeader, Some(1), Some(i + 2)))?;
            Ok((
                i,
                DistanceSeries {
                    name: ch.name.clone(),
                    distance_m: d,
                    source_row: ch.source_row,
                    unit: ch.unit.clone(),
                    cells: vec![Cell::blank(false); times_s.len()],
                },
            ))
        })
        .collect::<DataResult<Vec<_>>>()?;
    plan.sort_by(|a, b| a.1.distance_m.total_cmp(&b.1.distance_m));
    if let Some(pair) = plan
        .windows(2)
        .find(|p| p[0].1.distance_m == p[1].1.distance_m)
    {
        return Err(Error::new(
            ErrorKind::SpatialHeader,
            Some(1),
            Some(pair[1].0 + 2),
        ));
    }
    let time_axis = reader.time_axis();
    let mut cursors = (0..plan.len())
        .map(|_| Cursor::default())
        .collect::<Vec<_>>();
    let mut on_grid = vec![false; times_s.len()];
    let mut query = 0;
    let mut rows = 0;
    while let Some(row) = reader.next_row()? {
        rows += 1;
        while query < times_s.len() && times_s[query] <= row.time_s {
            on_grid[query] = times_s[query] == row.time_s;
            query += 1;
        }
        for ((source, output), cursor) in plan.iter_mut().zip(&mut cursors) {
            let Some(original) = row.values[*source] else {
                continue;
            };
            let suspect = options
                .accepted_range
                .is_some_and(|(lo, hi)| original < lo || original > hi);
            let right = Sample {
                time_s: row.time_s,
                value: original,
            };
            while cursor.next_query < query {
                let index = cursor.next_query;
                let t = times_s[index];
                let mut cell = Cell::blank(on_grid[index]);
                if t == row.time_s {
                    cell.original = Some(original);
                    cell.value = Some(original);
                    cell.origin = if suspect {
                        Origin::Suspect
                    } else {
                        Origin::Observed
                    };
                } else if let (false, Some(max_gap), Some(left)) =
                    (suspect, options.max_gap_s, cursor.left)
                {
                    let dt = right.time_s - left.time_s;
                    if t > left.time_s && dt <= max_gap {
                        let fraction = (t - left.time_s) / dt;
                        let value = (1. - fraction) * left.value + fraction * right.value;
                        if !value.is_finite() {
                            return Err(Error::new(
                                ErrorKind::MetricRange,
                                Some(rows + 1),
                                Some(*source + 2),
                            ));
                        }
                        cell.value = Some(value);
                        cell.origin = Origin::Linear {
                            left_s: left.time_s,
                            right_s: right.time_s,
                        };
                    }
                }
                output.cells[index] = cell;
                cursor.next_query += 1;
            }
            cursor.left = (!suspect).then_some(right);
        }
    }
    if rows == 0 {
        return Err(Error::new(ErrorKind::Empty, None, None));
    }
    for ((_, output), cursor) in plan.iter_mut().zip(cursors) {
        for (index, cell) in output.cells.iter_mut().enumerate().skip(cursor.next_query) {
            *cell = Cell::blank(on_grid[index]);
        }
    }
    Ok(Projection {
        time_axis,
        times_s: times_s.to_vec(),
        series: plan.into_iter().map(|(_, channel)| channel).collect(),
    })
}

impl Projection {
    /// Write a long-form surface/line export, including raw source presence
    /// and separate processing provenance. No missing value is exported as 0.
    pub fn write_csv(&self, mut output: impl Write) -> io::Result<()> {
        let legacy = self.series.iter().any(|s| s.source_row.is_some());
        output.write_all(b"time_s,time_axis,distance_m,name,unit,has_source_row,original,projected,origin,left_s,right_s")?;
        if legacy {
            output.write_all(b",source_sheet_row")?;
        }
        output.write_all(b"\n")?;
        for (i, time) in self.times_s.iter().enumerate() {
            for series in &self.series {
                let cell = &series.cells[i];
                write!(
                    output,
                    "{time},{},{},{},{},{},",
                    self.time_axis.as_str(),
                    series.distance_m,
                    series.name,
                    series.unit,
                    cell.has_source_row
                )?;
                csv_number(&mut output, cell.original)?;
                output.write_all(b",")?;
                csv_number(&mut output, cell.value)?;
                match cell.origin {
                    Origin::Observed => output.write_all(b",observed,,")?,
                    Origin::Suspect => output.write_all(b",suspect,,")?,
                    Origin::Missing => output.write_all(b",missing,,")?,
                    Origin::Unsampled => output.write_all(b",unsampled,,")?,
                    Origin::Linear { left_s, right_s } => {
                        write!(output, ",linear,{left_s},{right_s}")?
                    }
                }
                if legacy {
                    output.write_all(b",")?;
                    if let Some(row) = series.source_row {
                        write!(output, "{row}")?;
                    }
                }
                output.write_all(b"\n")?;
            }
        }
        Ok(())
    }
}

fn csv_number(output: &mut impl Write, value: Option<f64>) -> io::Result<()> {
    if let Some(x) = value {
        write!(output, "{x}")?;
    }
    Ok(())
}
