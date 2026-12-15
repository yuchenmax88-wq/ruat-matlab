//! Original-sample processing for a single physical row from a frozen capture.
//!
//! The plot projection is only an origin/provenance check. Its displayed
//! values never enter a processing computation, even at a real source time
//! whose originally empty cell has a display estimate.
use super::{
    Origin, ScienceCapture, SourceTimestamp, TimeAxis,
    processing::{
        LineFit, ProcessingOptions, ProcessingPoint, ProcessingResult, Reading, SmoothedSeries,
        SourceCell, fit_line, smooth_full_windows,
    },
};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaptureExclusion {
    Threshold,
    Missing,
    /// The raw field is still absent; these are display-only anchor times.
    MissingWithDisplayEstimate {
        left_s: f64,
        right_s: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapturedProcessingPoint {
    pub point: ProcessingPoint,
    pub label: String,
    pub authored_time: SourceTimestamp,
    /// Why the original cell is not an observation, independent of the
    /// analysis window (which can also exclude otherwise observed samples).
    pub exclusion: Option<CaptureExclusion>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalysisWindow {
    pub start_utc_s: f64,
    pub end_utc_s: f64,
    /// Explicit processing gap, not the capture's display interpolation gap.
    pub max_gap_s: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptureProcessingSeries {
    physical_row: usize,
    distance_m: f64,
    unit: String,
    accepted_range: Option<(f64, f64)>,
    points: Vec<CapturedProcessingPoint>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CaptureProcessingError {
    RowOutsideCapture {
        row: usize,
        first: usize,
        last: usize,
    },
    Replay(String),
    SourceNumeric {
        row: usize,
        column: usize,
    },
    Inconsistent(&'static str),
}

impl fmt::Display for CaptureProcessingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RowOutsideCapture { row, first, last } => write!(
                f,
                "P_PROCESS_CAPTURE_ROW physical row {row} outside retained rows {first}..={last}"
            ),
            Self::Replay(error) => write!(f, "P_PROCESS_CAPTURE_REPLAY {error}"),
            Self::SourceNumeric { row, column } => write!(
                f,
                "P_PROCESS_CAPTURE_SOURCE nonzero decimal underflows to zero (row {row}, column {column})"
            ),
            Self::Inconsistent(detail) => write!(f, "P_PROCESS_CAPTURE_SOURCE {detail}"),
        }
    }
}

impl std::error::Error for CaptureProcessingError {}

impl CaptureProcessingSeries {
    /// Use one exact one-based physical row, never a plot index or a nearest
    /// distance guess. The capture supplies the unit and declared threshold.
    /// UTC resolution is that of the validated legacy parser and binary64
    /// seconds, not a claim of exact sub-microsecond timing.
    pub fn from_capture(
        capture: &ScienceCapture,
        physical_row: usize,
    ) -> Result<Self, CaptureProcessingError> {
        use CaptureProcessingError::Inconsistent;
        let settings = capture.options();
        if !(settings.first_row..=settings.last_row).contains(&physical_row) {
            return Err(CaptureProcessingError::RowOutsideCapture {
                row: physical_row,
                first: settings.first_row,
                last: settings.last_row,
            });
        }
        check_original_lexemes(capture, physical_row)?;
        let (fiber, projected) = capture.replay().map_err(CaptureProcessingError::Replay)?;
        let (position, channel) = fiber
            .channels()
            .iter()
            .enumerate()
            .find(|(_, channel)| channel.source_row == Some(physical_row))
            .ok_or(Inconsistent("no raw channel for retained physical row"))?;
        let series = projected
            .series
            .iter()
            .find(|series| series.source_row == Some(physical_row))
            .ok_or(Inconsistent(
                "no projection origin for retained physical row",
            ))?;
        let distance_m = channel
            .distance_m
            .ok_or(Inconsistent("no exact distance for retained physical row"))?;
        let readings = fiber
            .readings(position)
            .ok_or(Inconsistent("missing original channel readings"))?;
        let observations = fiber.observations();
        let authored_times = fiber.timestamp_sources();
        let len = observations.len();
        if channel.unit != settings.unit
            || series.unit != settings.unit
            || series.distance_m.to_bits() != distance_m.to_bits()
            || series.name != channel.name
            || projected.time_axis != TimeAxis::UtcUnixSeconds
            || [
                readings.len(),
                authored_times.len(),
                projected.times_s.len(),
                series.cells.len(),
            ]
            .into_iter()
            .any(|n| n != len)
        {
            return Err(Inconsistent("raw and projected source metadata disagree"));
        }

        let mut points = Vec::with_capacity(len);
        for column in 0..len {
            let observation = &observations[column];
            let raw = readings[column];
            let projected_cell = series.cells[column];
            if !projected_cell.has_source_row
                || projected_cell.original.map(f64::to_bits) != raw.map(f64::to_bits)
                || projected.times_s[column].to_bits() != observation.time_s.to_bits()
            {
                return Err(Inconsistent(
                    "raw and projected source cell identities disagree",
                ));
            }
            let threshold = raw.is_some_and(|value| {
                settings
                    .projection
                    .accepted_range
                    .is_some_and(|(lo, hi)| value < lo || value > hi)
            });
            let (reading, exclusion) = match (raw, projected_cell.origin, threshold) {
                (Some(value), Origin::Observed, false) => (Reading::Observed(value), None),
                (Some(value), Origin::Suspect, true) => {
                    (Reading::Suspect(value), Some(CaptureExclusion::Threshold))
                }
                (None, Origin::Missing, false) => {
                    (Reading::Missing, Some(CaptureExclusion::Missing))
                }
                (None, Origin::Linear { left_s, right_s }, false)
                    if left_s < observation.time_s && observation.time_s < right_s =>
                {
                    (
                        Reading::Missing,
                        Some(CaptureExclusion::MissingWithDisplayEstimate { left_s, right_s }),
                    )
                }
                _ => return Err(Inconsistent("projected origin disagrees with the raw cell")),
            };
            points.push(CapturedProcessingPoint {
                point: ProcessingPoint {
                    source: SourceCell {
                        row: physical_row as u64,
                        column: column + 2, // Column A holds distances.
                    },
                    time_s: observation.time_s,
                    reading,
                },
                label: observation.label.clone(),
                authored_time: authored_times[column].clone(),
                exclusion,
            });
        }
        Ok(Self {
            physical_row,
            distance_m,
            unit: settings.unit.to_owned(),
            accepted_range: settings.projection.accepted_range,
            points,
        })
    }

    pub fn physical_row(&self) -> usize {
        self.physical_row
    }

    pub fn distance_m(&self) -> f64 {
        self.distance_m
    }

    pub fn unit(&self) -> &str {
        &self.unit
    }

    pub fn accepted_range(&self) -> Option<(f64, f64)> {
        self.accepted_range
    }

    pub fn points(&self) -> &[CapturedProcessingPoint] {
        &self.points
    }

    fn original_points(&self) -> Vec<ProcessingPoint> {
        self.points.iter().map(|source| source.point).collect()
    }

    fn options(&self, window: AnalysisWindow) -> ProcessingOptions<'_> {
        ProcessingOptions {
            unit: self.unit(),
            time_axis: TimeAxis::UtcUnixSeconds,
            start_s: window.start_utc_s,
            end_s: window.end_utc_s,
            max_gap_s: window.max_gap_s,
        }
    }

    pub fn fit_line(&self, window: AnalysisWindow) -> ProcessingResult<LineFit> {
        fit_line(&self.original_points(), self.options(window))
    }

    pub fn smooth_full_windows(
        &self,
        window: AnalysisWindow,
        width: usize,
    ) -> ProcessingResult<SmoothedSeries> {
        smooth_full_windows(&self.original_points(), self.options(window), width)
    }
}

// Use the original scanner's quoted-field dialect for the same physical
// row. Only the processing path gains this lexical underflow check. Old
// viewing and serialization still preserve every archived byte verbatim.
fn check_original_lexemes(
    capture: &ScienceCapture,
    physical_row: usize,
) -> Result<(), CaptureProcessingError> {
    let options = capture.options();
    let original = std::str::from_utf8(capture.selected_bytes())
        .ok()
        .and_then(|text| text.lines().nth(physical_row - options.first_row))
        .ok_or(CaptureProcessingError::Inconsistent(
            "missing retained source row",
        ))?;
    let fields = super::legacy::fields(original, physical_row as u64)
        .map_err(|error| CaptureProcessingError::Replay(error.to_string()))?;
    for (index, field) in fields.iter().enumerate() {
        let token = field.trim();
        if token.parse::<f64>().is_ok_and(|value| value == 0.)
            && token
                .split(['e', 'E'])
                .next()
                .is_some_and(|mantissa| mantissa.bytes().any(|byte| matches!(byte, b'1'..=b'9')))
        {
            return Err(CaptureProcessingError::SourceNumeric {
                row: physical_row,
                column: index + 1,
            });
        }
    }
    Ok(())
}
