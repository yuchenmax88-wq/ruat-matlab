use ruat::data::{
    Origin, ProjectionOptions, ScienceCapture, ScienceCaptureOptions, TimeAxis,
    processing::{FitSlope, ProcessingErrorKind, Reading, SourceCell},
    processing_capture::{
        AnalysisWindow, CaptureExclusion, CaptureProcessingError, CaptureProcessingSeries,
    },
};

const FIXTURE: &str = concat!(
    "编号,lead,zero,one,two,gap,four,five,spike,eight,nine,later,center,end,tail\n",
    "日期,2026/12/14,2026/12/15,2026/12/14,2026/12/14,2026/12/14,2026/12/15,2026/12/14,2026/12/15,2026/12/14,2026/12/14,2026/12/15,2026/12/14,2026/12/15,2026/12/14\n",
    "时间,23:59:58,00:00:00+08:00,16:00:01Z,11:00:02-05:00,17:00:03+01:00,00:00:04,16:00:05Z,00:00:07+08:00,11:00:08-05:00,16:00:09Z,00:00:14,17:00:15+01:00,00:00:16+08:00,16:00:20Z\n",
    "omitted physical row 4\n",
    "omitted physical row 5\n",
    "omitted physical row 6\n",
    "omitted physical row 7\n",
    "omitted physical row 8\n",
    "omitted physical row 9\n",
    "80,777,10,12,13,,20,21,800,43,44,80,82,85,999\n",
    "5,1,-0,2,3,4,5,6,7,8,9,10,11,12,13\n",
    "120,,,,,,,,,,,,,,\n",
);
const WIDE: &[u8] = include_bytes!("v06_legacy_native_wide.csv");
const UTC: f64 = 1_797_264_000.;
const WINDOW: AnalysisWindow = AnalysisWindow {
    start_utc_s: UTC,
    end_utc_s: UTC + 16.,
    max_gap_s: Some(3.),
};

fn config(first: usize, last: usize, display_gap_s: Option<f64>) -> ScienceCaptureOptions<'static> {
    ScienceCaptureOptions {
        first_row: first,
        last_row: last,
        default_offset: Some("+08:00"),
        unit: "degC",
        projection: ProjectionOptions {
            max_gap_s: display_gap_s,
            accepted_range: Some((0., 100.)),
        },
    }
}

fn select(capture: &ScienceCapture, row: usize) -> CaptureProcessingSeries {
    CaptureProcessingSeries::from_capture(capture, row).unwrap()
}

fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual:.17e} != {expected:.17e}"
    );
}

#[test]
fn raw_crop_join_keeps_authored_times_units_and_physical_cells() {
    let capture = ScienceCapture::capture(FIXTURE.as_bytes(), config(10, 12, Some(4.))).unwrap();
    let frame = capture.encode();
    let capture = ScienceCapture::decode(&frame).unwrap();
    let (_, grid) = capture.replay().unwrap();
    assert_eq!(grid.series[0].source_row, Some(11)); // Distances sort differently from source rows.
    assert_eq!(grid.series[1].source_row, Some(10));
    assert_eq!(grid.series[1].cells[4].value, Some(16.5));
    assert!(matches!(
        grid.series[1].cells[4].origin,
        Origin::Linear { .. }
    ));
    let raw = select(&capture, 10);
    assert_eq!(raw.physical_row(), 10);
    assert_eq!(raw.unit(), "degC");
    assert_eq!(raw.distance_m(), 80.);
    assert_eq!(raw.accepted_range(), Some((0., 100.)));
    let points = raw.points();
    assert_eq!(points.len(), 14);
    let absolute_offsets = [-2., 0., 1., 2., 3., 4., 5., 7., 8., 9., 14., 15., 16., 20.];
    for (i, (point, offset)) in points.iter().zip(absolute_offsets).enumerate() {
        assert_eq!(
            point.point.source,
            SourceCell {
                row: 10,
                column: i + 2
            }
        );
        assert_eq!(point.point.time_s.to_bits(), (UTC + offset).to_bits());
    }
    assert_eq!(points[0].authored_time.date, "2026/12/14");
    assert_eq!(points[0].authored_time.clock, "23:59:58");
    assert_eq!(points[0].authored_time.offset, "+08:00");
    assert!(points[0].authored_time.used_default_offset);
    assert_eq!(points[2].authored_time.offset, "Z");
    assert_eq!(points[3].authored_time.offset, "-05:00");
    assert!(!points[3].authored_time.used_default_offset);
    assert_eq!(points[4].label, "gap");
    assert_eq!(points[4].point.reading, Reading::Missing);
    assert_eq!(
        points[4].exclusion,
        Some(CaptureExclusion::MissingWithDisplayEstimate {
            left_s: UTC + 2.,
            right_s: UTC + 4.,
        })
    );
    assert_eq!(points[7].point.reading, Reading::Suspect(800.));
    assert_eq!(points[7].exclusion, Some(CaptureExclusion::Threshold));
    assert_eq!(points[13].point.reading, Reading::Suspect(999.));
    assert_eq!(select(&capture, 11).distance_m(), 5.);
    let Reading::Observed(signed_zero) = select(&capture, 11).points()[1].point.reading else {
        panic!("source −0 must remain an observation");
    };
    assert_eq!(signed_zero.to_bits(), (-0.0_f64).to_bits());
    let blank = select(&capture, 12);
    assert!(
        blank
            .points()
            .iter()
            .all(|x| x.exclusion == Some(CaptureExclusion::Missing))
    );
    assert!(
        blank
            .smooth_full_windows(WINDOW, 3)
            .unwrap()
            .points
            .is_empty()
    );
    assert_eq!(
        blank.fit_line(WINDOW).unwrap_err().kind,
        ProcessingErrorKind::Rank
    );
    for row in [0, 9, 13] {
        assert_eq!(
            CaptureProcessingSeries::from_capture(&capture, row).unwrap_err(),
            CaptureProcessingError::RowOutsideCapture {
                row,
                first: 10,
                last: 12
            }
        );
    }
    assert_eq!(capture.encode(), frame);
}

#[test]
fn bounded_fit_and_full_windows_admit_no_display_estimates_or_spikes() {
    let plotted = ScienceCapture::capture(FIXTURE.as_bytes(), config(10, 12, Some(4.))).unwrap();
    let raw_only = ScienceCapture::capture(FIXTURE.as_bytes(), config(10, 12, None)).unwrap();
    let series = select(&plotted, 10);
    let raw_only = select(&raw_only, 10);
    assert_eq!(
        raw_only.points()[4].exclusion,
        Some(CaptureExclusion::Missing)
    );
    let fit = series.fit_line(WINDOW).unwrap();
    let smooth = series.smooth_full_windows(WINDOW, 3).unwrap();
    assert_eq!(fit, raw_only.fit_line(WINDOW).unwrap());
    assert_eq!(smooth, raw_only.smooth_full_windows(WINDOW, 3).unwrap());
    assert_eq!(fit.scope, smooth.scope);
    assert_eq!(fit.scope.time_axis, TimeAxis::UtcUnixSeconds);
    assert_eq!(fit.scope.unit, "degC");
    assert_eq!(fit.scope.max_gap_s, Some(3.));
    let counts = fit.scope.counts;
    assert_eq!(
        (
            counts.source,
            counts.outside_window,
            counts.observed,
            counts.suspect,
            counts.missing
        ),
        (14, 2, 10, 1, 1),
    );
    assert_eq!(
        (counts.derived, counts.segments, counts.gap_splits),
        (0, 4, 1)
    );
    assert_eq!(
        fit.scope
            .segments
            .iter()
            .map(|s| (s.first.source.column, s.last.source.column, s.observed))
            .collect::<Vec<_>>(),
        [(3, 5, 3), (7, 8, 2), (10, 11, 2), (12, 14, 3)]
    );
    assert_eq!(
        fit.used.iter().map(|p| p.source.column).collect::<Vec<_>>(),
        [3, 4, 5, 7, 8, 10, 11, 12, 13, 14]
    );
    let FitSlope::Resolved(slope) = fit.slope else {
        panic!("expected resolved slope");
    };
    assert_eq!(fit.anchor.time_s, UTC);
    near(slope, 8195. / 1602., 2e-12);
    near(
        fit.anchor.original_baseline + fit.anchor.fitted_offset,
        5039. / 1602.,
        2e-11,
    );
    assert_eq!(smooth.points.len(), 2);
    let [first, last] = smooth.points.as_slice() else {
        unreachable!()
    };
    assert_eq!(
        (
            first.first.source.column,
            first.center.source.column,
            first.last.source.column
        ),
        (3, 4, 5)
    );
    assert_eq!(
        (
            last.first.source.column,
            last.center.source.column,
            last.last.source.column
        ),
        (12, 13, 14)
    );
    near(first.mean, 35. / 3., 2e-11);
    near(last.mean, 247. / 3., 2e-11);
    // The input plot still allowed estimates. Only changing analysis gap
    // changes which fully observed runs are eligible for windowing.
    let no_analysis_gap = AnalysisWindow {
        max_gap_s: None,
        ..WINDOW
    };
    let smooth = series.smooth_full_windows(no_analysis_gap, 3).unwrap();
    assert_eq!(
        (smooth.scope.counts.segments, smooth.scope.counts.gap_splits),
        (3, 0)
    );
    assert_eq!(smooth.points.len(), 4);
}

#[test]
fn original_w5_fixture_keeps_real_rows_and_does_not_convert_display_32_to_reading() {
    let capture = ScienceCapture::capture(WIDE, config(10, 68, Some(8.))).unwrap();
    let row_10 = select(&capture, 10);
    let row_20 = select(&capture, 20);
    let fitted = row_10
        .fit_line(AnalysisWindow {
            start_utc_s: UTC - 2.,
            end_utc_s: UTC + 5.,
            max_gap_s: None,
        })
        .unwrap();
    let FitSlope::Resolved(slope) = fitted.slope else {
        panic!("expected resolved slope");
    };
    near(slope, 1., 1e-14);
    assert_eq!(fitted.used.len(), 4);
    let (_, grid) = capture.replay().unwrap();
    assert_eq!(row_20.distance_m(), 40.);
    assert_eq!(
        grid.series
            .iter()
            .find(|x| x.source_row == Some(20))
            .unwrap()
            .cells[1]
            .value,
        Some(32.)
    );
    assert_eq!(row_20.points()[1].point.reading, Reading::Missing);
    assert!(matches!(
        row_20.points()[1].exclusion,
        Some(CaptureExclusion::MissingWithDisplayEstimate { .. })
    ));
    let row_30 = select(&capture, 30);
    assert_eq!(
        row_30.points()[2].point.source,
        SourceCell { row: 30, column: 4 }
    );
    assert_eq!(row_30.points()[2].point.reading, Reading::Suspect(400.));
    assert_eq!(
        row_30.points()[2].exclusion,
        Some(CaptureExclusion::Threshold)
    );
}

#[test]
fn utc_precision_limit_is_explicit() {
    let source = concat!(
        "label,a,b,c\n",
        "date,2026/12/15,2026/12/15,2026/12/15\n",
        "time,00:00:00.000000,00:00:00.000001,00:00:00.000010\n",
        "1,0,1,2\n",
    );
    let captured = ScienceCapture::capture(source.as_bytes(), config(4, 4, None)).unwrap();
    let series = select(&captured, 4);
    assert_eq!(series.points()[1].authored_time.clock, "00:00:00.000001");
    let error = series.fit_line(WINDOW).unwrap_err();
    assert_eq!(error.kind, ProcessingErrorKind::Precision);
    assert_eq!(error.source, Some(SourceCell { row: 4, column: 3 }));
    let separated = source.replace(",00:00:00.000001", ",00:00:00.000005");
    let captured = ScienceCapture::capture(separated.as_bytes(), config(4, 4, None)).unwrap();
    assert!(select(&captured, 4).fit_line(WINDOW).is_ok());
}
