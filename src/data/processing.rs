//! Bounded operations on one explicitly selected stream of original samples.
//! No file access or plotting envelope is involved. The caller supplies the
//! actual value origin and physical cell for each row, not a displayed value.
use super::TimeAxis;
use crate::{Matrix, Unit};
use std::{collections::BTreeSet, fmt};

pub const MAX_PROCESSING_POINTS: usize = 4096;
pub const MAX_SMOOTH_WINDOW: usize = 255;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SourceCell {
    pub row: u64,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading {
    Observed(f64),
    Suspect(f64),
    Missing,
    Derived(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessingPoint {
    pub source: SourceCell,
    pub time_s: f64,
    pub reading: Reading,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessingOptions<'a> {
    pub unit: &'a str,
    pub time_axis: TimeAxis,
    /// Inclusive analysis limits, in the same seconds axis as the input.
    pub start_s: f64,
    pub end_s: f64,
    /// Separate consecutive observed points whose interval is greater than
    /// this limit. If None, only explicit non-observations split runs.
    pub max_gap_s: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ProcessingCounts {
    pub source: usize,
    pub outside_window: usize,
    pub observed: usize,
    pub suspect: usize,
    pub missing: usize,
    pub derived: usize,
    pub segments: usize,
    pub gap_splits: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleKey {
    pub source: SourceCell,
    pub time_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessingSegment {
    pub first: SampleKey,
    pub last: SampleKey,
    pub observed: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcessingScope {
    pub time_axis: TimeAxis,
    pub unit: String,
    pub start_s: f64,
    pub end_s: f64,
    pub max_gap_s: Option<f64>,
    pub counts: ProcessingCounts,
    pub segments: Vec<ProcessingSegment>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessingErrorKind {
    Limit,
    Unit,
    Options,
    Source,
    Reading,
    Timeline,
    Precision,
    Rank,
    Range,
    WindowWidth,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessingError {
    pub kind: ProcessingErrorKind,
    pub source: Option<SourceCell>,
    pub detail: &'static str,
}

impl fmt::Display for ProcessingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P_PROCESS_{:?}: {}", self.kind, self.detail)?;
        if let Some(source) = self.source {
            write!(f, " (row {}, column {})", source.row, source.column)?;
        }
        Ok(())
    }
}

impl std::error::Error for ProcessingError {}

pub type ProcessingResult<T> = Result<T, ProcessingError>;

fn fault(
    kind: ProcessingErrorKind,
    point: Option<ProcessingPoint>,
    detail: &'static str,
) -> ProcessingError {
    ProcessingError {
        kind,
        source: point.map(|p| p.source),
        detail,
    }
}

impl ProcessingPoint {
    fn key(self) -> SampleKey {
        SampleKey {
            source: self.source,
            time_s: self.time_s,
        }
    }

    fn observed(self) -> f64 {
        match self.reading {
            Reading::Observed(v) => v,
            _ => unreachable!("validated observed run"),
        }
    }
}

fn ulp(x: f64) -> f64 {
    let x = x.abs();
    let up = f64::from_bits(x.to_bits() + 1);
    if up.is_finite() {
        up - x
    } else {
        x - f64::from_bits(x.to_bits() - 1)
    }
}

struct Plan<'a> {
    scope: ProcessingScope,
    runs: Vec<&'a [ProcessingPoint]>,
}

fn plan<'a>(
    input: &'a [ProcessingPoint],
    options: ProcessingOptions<'_>,
) -> ProcessingResult<Plan<'a>> {
    if input.is_empty() || input.len() > MAX_PROCESSING_POINTS {
        return Err(fault(
            ProcessingErrorKind::Limit,
            None,
            "need 1..4096 source observations before window selection",
        ));
    }
    Unit::parse(options.unit).map_err(|_| {
        fault(
            ProcessingErrorKind::Unit,
            None,
            "invalid declared channel unit",
        )
    })?;
    if !options.start_s.is_finite()
        || !options.end_s.is_finite()
        || options.end_s < options.start_s
        || !(options.end_s - options.start_s).is_finite()
        || options.max_gap_s.is_some_and(|g| !g.is_finite() || g <= 0.)
    {
        return Err(fault(
            ProcessingErrorKind::Options,
            None,
            "finite ordered analysis window and positive optional maximum gap required",
        ));
    }
    let mut counts = ProcessingCounts {
        source: input.len(),
        ..ProcessingCounts::default()
    };
    let mut seen = BTreeSet::new();
    let mut runs = Vec::new();
    let mut start = None;
    for (i, &point) in input.iter().enumerate() {
        if point.source.row == 0 || point.source.column == 0 || !seen.insert(point.source) {
            return Err(fault(
                ProcessingErrorKind::Source,
                Some(point),
                "need unique one-based source rows and columns",
            ));
        }
        if !point.time_s.is_finite()
            || i > 0
                && (point.time_s <= input[i - 1].time_s
                    || !(point.time_s - input[i - 1].time_s).is_finite())
        {
            return Err(fault(
                ProcessingErrorKind::Timeline,
                Some(point),
                "source times must remain strictly increasing in binary64",
            ));
        }
        let observation = match point.reading {
            Reading::Observed(v) | Reading::Suspect(v) | Reading::Derived(v) => Some(v),
            Reading::Missing => None,
        };
        if observation.is_some_and(|v| !v.is_finite()) {
            return Err(fault(
                ProcessingErrorKind::Reading,
                Some(point),
                "source and derived readings must be finite",
            ));
        }
        let inside = options.start_s <= point.time_s && point.time_s <= options.end_s;
        let admissible = if inside {
            match point.reading {
                Reading::Observed(_) => counts.observed += 1,
                Reading::Suspect(_) => counts.suspect += 1,
                Reading::Missing => counts.missing += 1,
                Reading::Derived(_) => counts.derived += 1,
            }
            matches!(point.reading, Reading::Observed(_))
        } else {
            counts.outside_window += 1;
            false
        };
        if !admissible {
            if let Some(b) = start.take() {
                runs.push(&input[b..i]);
            }
            continue;
        }
        if let Some(b) = start {
            let prior = input[i - 1];
            let dt = point.time_s - prior.time_s;
            if options.max_gap_s.is_some_and(|max| dt > max) {
                runs.push(&input[b..i]);
                counts.gap_splits += 1;
                start = Some(i);
            } else if options.time_axis == TimeAxis::UtcUnixSeconds
                && dt <= 8. * ulp(point.time_s).max(ulp(prior.time_s))
            {
                return Err(fault(
                    ProcessingErrorKind::Precision,
                    Some(point),
                    "adjacent UTC samples within eight binary64 steps; no reliable relative spacing",
                ));
            }
        } else {
            start = Some(i);
        }
    }
    if let Some(b) = start {
        runs.push(&input[b..]);
    }
    counts.segments = runs.len();
    let segments = runs
        .iter()
        .map(|run| ProcessingSegment {
            first: run[0].key(),
            last: run[run.len() - 1].key(),
            observed: run.len(),
        })
        .collect();
    Ok(Plan {
        scope: ProcessingScope {
            time_axis: options.time_axis,
            unit: options.unit.to_owned(),
            start_s: options.start_s,
            end_s: options.end_s,
            max_gap_s: options.max_gap_s,
            counts,
            segments,
        },
        runs,
    })
}

fn compensated(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut sum, mut residual): (f64, f64) = (0., 0.);
    for x in values {
        let next = sum + x;
        residual += if sum.abs() >= x.abs() {
            (sum - next) + x
        } else {
            (x - next) + sum
        };
        sum = next;
    }
    sum + residual
}

// Factor the exponent before multiplying or dividing to avoid spurious
// intermediate overflow/underflow. All callers check the final result.
fn scale_ratio(x: f64, y: f64, divisor: f64) -> f64 {
    if x == 0. || y == 0. {
        return x * y;
    }
    fn split(x: f64) -> (f64, i32) {
        let x = x.abs();
        let adjust = if x < f64::MIN_POSITIVE { 54 } else { 0 };
        let v = if adjust == 0 {
            x
        } else {
            x * 18_014_398_509_481_984.
        };
        let bits = v.to_bits();
        (
            f64::from_bits((bits & ((1_u64 << 52) - 1)) | (1023_u64 << 52)),
            (bits >> 52) as i32 - 1023 - adjust,
        )
    }
    let (a, u) = split(x);
    let (b, v) = split(y);
    let (c, w) = split(divisor);
    let mut exponent = u + v - w;
    let mut significand = a * b / c;
    if significand >= 2. {
        exponent += 1;
        significand *= 0.5;
    } else if significand < 1. {
        exponent -= 1;
        significand *= 2.;
    }
    let abs = match exponent {
        -1022..=1023 => significand * f64::from_bits(((exponent + 1023) as u64) << 52),
        -1074..=-1023 => significand * f64::from_bits(1_u64 << (exponent + 1074)),
        -1075 => (0.5 * significand) * f64::from_bits(1),
        _ if exponent > 1023 => f64::INFINITY,
        _ => 0.,
    };
    abs.copysign(x)
}

fn value_deltas(points: &[ProcessingPoint], origin: f64) -> ProcessingResult<(Vec<f64>, f64)> {
    let mut scale = 0_f64;
    let mut values = Vec::with_capacity(points.len());
    for &p in points {
        let d = p.observed() - origin;
        if !d.is_finite() {
            return Err(fault(
                ProcessingErrorKind::Range,
                Some(p),
                "value range too wide for translated fitting/smoothing",
            ));
        }
        scale = scale.max(d.abs());
        values.push(d);
    }
    if scale > 0. {
        for (i, d) in values.iter_mut().enumerate() {
            let ratio = *d / scale;
            if *d != 0. && ratio == 0. {
                return Err(fault(
                    ProcessingErrorKind::Precision,
                    Some(points[i]),
                    "nonzero translated value collapses under common scaling",
                ));
            }
            *d = ratio;
        }
    }
    Ok((values, scale))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FitSlope {
    /// Exact zero for constant recorded readings, not an instrument claim.
    ConstantRecord,
    /// Delta of the recorded unit per second. For affine temperatures this
    /// is a temperature difference, not an absolute affine unit quotient.
    Resolved(f64),
    /// The local coefficient is not distinguishable from the method's
    /// roundoff bound. Do not report its sign or claim an exact zero.
    BelowRoundoff,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitAnchor {
    pub time_s: f64,
    /// Store the offset separately to avoid hiding it below one ULP of the
    /// (potentially large) recorded baseline.
    pub original_baseline: f64,
    pub fitted_offset: f64,
    pub combined_is_rounded: bool,
    /// Combining the split terms almost cancels the fitted value.
    pub combined_below_roundoff: bool,
    pub offset_below_roundoff: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineFit {
    pub scope: ProcessingScope,
    pub used: Vec<ProcessingPoint>,
    pub anchor: FitAnchor,
    pub slope: FitSlope,
    pub slope_roundoff_per_s: Option<f64>,
    /// Sum of squared residuals divided by the square of value_scale.
    pub normalized_sse: f64,
    pub value_scale: f64,
    /// Original reading units; None means not resolved against roundoff.
    pub rmse: Option<f64>,
    /// None for a constant series or unresolved residual.
    pub r_squared: Option<f64>,
}

pub const LINE_FIT_METHOD: &str = "centered_scaled_linear_qr";

/// Global comparison of all admitted original samples in the explicit time
/// window. Spans across multiple observed runs are reported; the function
/// does not create new fitted samples, extrapolate or bridge missing runs.
pub fn fit_line(
    input: &[ProcessingPoint],
    options: ProcessingOptions<'_>,
) -> ProcessingResult<LineFit> {
    let Plan { scope, runs } = plan(input, options)?;
    let used: Vec<_> = runs.iter().flat_map(|r| r.iter().copied()).collect();
    if used.len() < 2 {
        return Err(fault(
            ProcessingErrorKind::Rank,
            used.first().copied(),
            "a line requires at least two admitted original observations",
        ));
    }
    let n = used.len();
    let t0 = used[0].time_s;
    let x_span = used[n - 1].time_s - t0;
    if !x_span.is_finite() || x_span <= 0. {
        return Err(fault(
            ProcessingErrorKind::Range,
            used.last().copied(),
            "fitted time span is not representable",
        ));
    }
    let mut x = Vec::with_capacity(n);
    for &p in &used {
        let u = (p.time_s - t0) / x_span;
        if !(0. ..=1.).contains(&u) || x.last().is_some_and(|&prior| prior >= u) {
            return Err(fault(
                ProcessingErrorKind::Precision,
                Some(p),
                "distinct source times collapse on the normalized fit axis",
            ));
        }
        x.push(u);
    }

    let base = used[0].observed();
    let y_scope = value_deltas(&used, base)?;
    let (y, y_scale) = y_scope;
    if y_scale == 0. {
        return Ok(LineFit {
            scope,
            used,
            anchor: FitAnchor {
                time_s: t0,
                original_baseline: base,
                fitted_offset: 0.,
                combined_is_rounded: false,
                combined_below_roundoff: false,
                offset_below_roundoff: false,
            },
            slope: FitSlope::ConstantRecord,
            slope_roundoff_per_s: None,
            normalized_sse: 0.,
            value_scale: 0.,
            rmse: Some(0.),
            r_squared: None,
        });
    }

    let nf = n as f64;
    let center = compensated(x.iter().copied()) / nf;
    for value in &mut x {
        *value -= center;
    }
    // Distinct normalized positions can still collapse in the centered
    // representation. Fail closed before fitting in those cases as well.
    for (i, pair) in x.windows(2).enumerate() {
        if pair[0] >= pair[1] {
            return Err(fault(
                ProcessingErrorKind::Precision,
                Some(used[i + 1]),
                "distinct source times collapse after centering",
            ));
        }
    }
    let radius = (compensated(x.iter().map(|v| v * v)) / nf).sqrt();
    if !radius.is_finite() || radius <= 32. * nf * f64::EPSILON {
        return Err(fault(
            ProcessingErrorKind::Rank,
            None,
            "centered time column cannot resolve a second coefficient",
        ));
    }

    let design: Vec<_> = x.iter().flat_map(|&u| [1., u]).collect();
    let solver_error = |_| {
        fault(
            ProcessingErrorKind::Rank,
            None,
            "conditioned line solve did not return finite coefficients",
        )
    };
    let coefficients = Matrix::new(n, 2, design)
        .and_then(|a| a.solve(&Matrix::new(n, 1, y.clone())?))
        .map_err(solver_error)?;
    let a = coefficients.values()[0];
    let b = coefficients.values()[1];
    let anchor_relative = (-center).mul_add(b, a);
    let level_shift = scale_ratio(anchor_relative, y_scale, 1.);
    let anchor_value = base + level_shift;
    let qr_floor = 64. * nf * f64::EPSILON / radius;
    if !anchor_value.is_finite() || !level_shift.is_finite() {
        return Err(fault(
            ProcessingErrorKind::Range,
            Some(used[0]),
            "fitted anchor is outside the reading range of binary64",
        ));
    }
    let slope_uncertainty = scale_ratio(qr_floor, y_scale, x_span);
    let slope = if b.abs() <= qr_floor {
        FitSlope::BelowRoundoff
    } else {
        let v = scale_ratio(b, y_scale, x_span);
        if !v.is_finite() || v == 0. {
            return Err(fault(
                if v == 0. {
                    ProcessingErrorKind::Precision
                } else {
                    ProcessingErrorKind::Range
                },
                Some(used[n - 1]),
                "resolved coefficient cannot be expressed in reading units per second",
            ));
        }
        FitSlope::Resolved(v)
    };

    let residuals = x.iter().zip(&y).map(|(&u, &v)| {
        let e = b.mul_add(u, a) - v;
        e * e
    });
    let sse = compensated(residuals);
    let normalized_rmse = (sse / nf).sqrt();
    let (rmse, r_squared) = if normalized_rmse > qr_floor {
        let error = scale_ratio(normalized_rmse, y_scale, 1.);
        if !error.is_finite() || error == 0. {
            return Err(fault(
                if error == 0. {
                    ProcessingErrorKind::Precision
                } else {
                    ProcessingErrorKind::Range
                },
                None,
                "resolved residual cannot be expressed in original reading units",
            ));
        }
        let mean = compensated(y.iter().copied()) / nf;
        let sst = compensated(y.iter().map(|&v| (v - mean).powi(2)));
        if sst <= 0. || !sst.is_finite() || sse / sst > 1. + qr_floor {
            return Err(fault(
                ProcessingErrorKind::Precision,
                None,
                "residual exceeds reliable variance bounds",
            ));
        }
        (Some(error), Some((1. - sse / sst).max(0.)))
    } else {
        (None, None)
    };

    Ok(LineFit {
        scope,
        used,
        anchor: FitAnchor {
            time_s: t0,
            original_baseline: base,
            fitted_offset: level_shift,
            combined_is_rounded: anchor_value - base != level_shift,
            combined_below_roundoff: anchor_value.abs()
                <= qr_floor * base.abs().max(level_shift.abs()),
            offset_below_roundoff: anchor_relative.abs() <= qr_floor || level_shift == 0.,
        },
        slope,
        slope_roundoff_per_s: (slope_uncertainty.is_finite() && slope_uncertainty > 0.)
            .then_some(slope_uncertainty),
        normalized_sse: sse,
        value_scale: y_scale,
        rmse,
        r_squared,
    })
}

// Sum the exact binary64 inputs in units of the smallest positive f64.
// A finite sample occupies at most 2098 bits; 255 terms need at most 2106.
// Keeping separate signs avoids composition-order dependent cancellation.
// Integer division by the window width precedes nearest-even rounding;
// neither a large intermediate sum nor division can hide a tiny real term.
const SUM_LIMBS: usize = 34;

fn exact_window_mean(window: &[ProcessingPoint]) -> ProcessingResult<f64> {
    fn add(words: &mut [u64; SUM_LIMBS], mut index: usize, mut word: u64) {
        while word != 0 {
            let (next, carry) = words[index].overflowing_add(word);
            words[index] = next;
            word = u64::from(carry);
            index += 1;
        }
    }

    let mut positive = [0_u64; SUM_LIMBS];
    let mut negative = [0_u64; SUM_LIMBS];
    for point in window {
        let raw = point.observed().to_bits();
        let exponent = (raw >> 52 & 0x7ff) as usize;
        let fraction = raw & ((1 << 52) - 1);
        let significand = if exponent == 0 {
            fraction
        } else {
            (1 << 52) | fraction
        };
        let shift = exponent.saturating_sub(1);
        let (word, bit) = (shift / 64, shift % 64);
        let target = if raw >> 63 == 0 {
            &mut positive
        } else {
            &mut negative
        };
        add(target, word, significand << bit);
        if bit != 0 {
            add(target, word + 1, significand >> (64 - bit));
        }
    }
    let sign = positive.iter().rev().cmp(negative.iter().rev());
    if sign.is_eq() {
        return Ok(0.);
    }
    let (mut magnitude, subtract) = if sign.is_lt() {
        (negative, positive)
    } else {
        (positive, negative)
    };
    let mut borrow = false;
    for (word, other) in magnitude.iter_mut().zip(subtract) {
        let (partial, a) = word.overflowing_sub(other);
        let (final_word, b) = partial.overflowing_sub(u64::from(borrow));
        *word = final_word;
        borrow = a || b;
    }
    debug_assert!(!borrow);

    let denominator = window.len() as u128;
    let mut remainder = 0_u128;
    for word in magnitude.iter_mut().rev() {
        let part = (remainder << 64) | u128::from(*word);
        *word = (part / denominator) as u64;
        remainder = part % denominator;
    }
    let highest = magnitude
        .iter()
        .rposition(|&word| word != 0)
        .map_or(0, |i| i * 64 + 63 - magnitude[i].leading_zeros() as usize);
    let sign_bit = if sign.is_lt() { 1_u64 << 63 } else { 0 };
    let half_round_up =
        |base: u64| 2 * remainder > denominator || 2 * remainder == denominator && base & 1 != 0;

    let raw = if highest < 52 {
        // The quotient is already in minimum-subnormal units. Rounding up
        // may produce the smallest normal value without a special case.
        magnitude[0] + u64::from(half_round_up(magnitude[0]))
    } else {
        let shift = highest - 52;
        let word = shift / 64;
        let bit = shift % 64;
        let mut significand = magnitude[word] >> bit;
        if bit != 0 {
            significand |= magnitude[word + 1] << (64 - bit);
        }
        let round_up = if shift == 0 {
            half_round_up(significand)
        } else {
            let guard_index = shift - 1;
            let (guard_word, guard_bit) = (guard_index / 64, guard_index % 64);
            let guard = magnitude[guard_word] & (1_u64 << guard_bit) != 0;
            let sticky = remainder != 0
                || magnitude[guard_word] & ((1_u64 << guard_bit) - 1) != 0
                || magnitude[..guard_word].iter().any(|&v| v != 0);
            guard && (sticky || significand & 1 != 0)
        };
        significand += u64::from(round_up);
        let mut exponent = highest - 51;
        if significand == 1 << 53 {
            significand >>= 1;
            exponent += 1;
        }
        ((exponent as u64) << 52) | (significand & ((1_u64 << 52) - 1))
    };
    let result = f64::from_bits(sign_bit | raw);
    let point = Some(window[window.len() / 2]);
    if result == 0. {
        return Err(fault(
            ProcessingErrorKind::Precision,
            point,
            "the exact nonzero window mean rounds to zero",
        ));
    }
    if !result.is_finite() {
        return Err(fault(
            ProcessingErrorKind::Range,
            point,
            "exact window mean is outside binary64",
        ));
    }
    Ok(result)
}

pub const FULL_WINDOW_MEAN_METHOD: &str = "centered_full_count_window_mean";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeanPrecision {
    ConstantRecord,
    Resolved,
    /// The correction under the large center can round away when shown as
    /// one f64. Its split value is still available.
    RoundedOrNearCancellation,
    /// Exact sum of the stored binary64 observations; mean rounded to nearest-even.
    RecoveredByExactSum,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmoothedPoint {
    pub segment: usize,
    pub center: ProcessingPoint,
    pub first: SampleKey,
    pub last: SampleKey,
    pub mean: f64,
    /// None when the reconstruction needed exact summation instead of a
    /// uniformly trustworthy split correction.
    pub correction: Option<f64>,
    pub precision: MeanPrecision,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SmoothedSeries {
    pub scope: ProcessingScope,
    pub window_points: usize,
    pub points: Vec<SmoothedPoint>,
}

/// An odd, full, equally weighted sample-count window, not a time-weighted
/// integral. Missing, suspect and derived samples are barriers. Short runs
/// and their endpoints produce no new values.
pub fn smooth_full_windows(
    input: &[ProcessingPoint],
    options: ProcessingOptions<'_>,
    window_points: usize,
) -> ProcessingResult<SmoothedSeries> {
    if !(3..=MAX_SMOOTH_WINDOW).contains(&window_points) || window_points.is_multiple_of(2) {
        return Err(fault(
            ProcessingErrorKind::WindowWidth,
            None,
            "smoothing requires an odd sample count from 3 to 255",
        ));
    }
    let Plan { scope, runs } = plan(input, options)?;
    let midpoint = window_points / 2;
    let nf = window_points as f64;
    let mut points = Vec::new();
    for (segment, run) in runs.iter().enumerate() {
        for window in run.windows(window_points) {
            let center = window[midpoint];
            let origin = center.observed();
            let exact = || -> ProcessingResult<(f64, Option<f64>, MeanPrecision)> {
                Ok((
                    exact_window_mean(window)?,
                    None,
                    MeanPrecision::RecoveredByExactSum,
                ))
            };
            let mixed_sign = window.iter().any(|p| p.observed() < 0.)
                && window.iter().any(|p| p.observed() > 0.);
            let (mean, correction, precision) = if mixed_sign {
                // Translating opposite signs can discard an absolutely small
                // term that still dominates the final mean after cancellation.
                exact()?
            } else {
                match value_deltas(window, origin) {
                    Ok((_, 0.)) => (origin, Some(0.), MeanPrecision::ConstantRecord),
                    Ok((normalized, scale)) => {
                        let avg = compensated(normalized) / nf;
                        let delta = scale_ratio(avg, scale, 1.);
                        let mean = origin + delta;
                        let floor = 32. * nf * f64::EPSILON;
                        let severe_reconstruction =
                            mean.abs() <= floor * origin.abs().max(delta.abs());
                        if !mean.is_finite()
                            || !delta.is_finite()
                            || avg.abs() <= floor
                            || delta == 0.
                            || severe_reconstruction
                        {
                            exact()?
                        } else if mean - origin != delta {
                            (mean, Some(delta), MeanPrecision::RoundedOrNearCancellation)
                        } else {
                            (mean, Some(delta), MeanPrecision::Resolved)
                        }
                    }
                    Err(_) => exact()?,
                }
            };
            points.push(SmoothedPoint {
                segment,
                center,
                first: window[0].key(),
                last: window[window.len() - 1].key(),
                mean,
                correction,
                precision,
            });
        }
    }
    Ok(SmoothedSeries {
        scope,
        window_points,
        points,
    })
}
