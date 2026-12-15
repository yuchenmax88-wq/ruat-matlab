use ruat::data::processing::{
    FitSlope, MAX_PROCESSING_POINTS, MeanPrecision, ProcessingErrorKind, ProcessingOptions,
    ProcessingPoint, Reading, SourceCell, fit_line, smooth_full_windows,
};
use ruat::data::{TimeAxis, parse_timestamp};

fn point(index: usize, t: f64, reading: Reading) -> ProcessingPoint {
    ProcessingPoint {
        source: SourceCell {
            row: 10,
            column: index + 2,
        },
        time_s: t,
        reading,
    }
}

fn points(series: &[(f64, f64)]) -> Vec<ProcessingPoint> {
    series
        .iter()
        .enumerate()
        .map(|(i, &(t, v))| point(i, t, Reading::Observed(v)))
        .collect()
}

fn options<'a>(unit: &'a str, a: f64, b: f64) -> ProcessingOptions<'a> {
    ProcessingOptions {
        unit,
        time_axis: TimeAxis::Seconds,
        start_s: a,
        end_s: b,
        max_gap_s: None,
    }
}

fn near(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual:.17e} vs {expected:.17e}, limit {tolerance:.17e}"
    );
}

fn slope(s: FitSlope) -> f64 {
    match s {
        FitSlope::Resolved(v) => v,
        other => panic!("non-resolved slope: {other:?}"),
    }
}

#[test]
fn noisy_irregular_fit_matches_a_closed_form_orthogonality_oracle() {
    // y = 4 + 2t + e. Both sum(e) and sum(t*e) are zero exactly.
    // e = [1,-2,2,-1]; SSE=10 and SST=50.
    let samples = points(&[(0., 5.), (1., 4.), (3., 12.), (4., 11.)]);
    let frozen = samples.clone();
    let result = fit_line(&samples, options("degC", 0., 4.)).unwrap();
    near(slope(result.slope), 2., 2e-13);
    near(
        result.anchor.original_baseline + result.anchor.fitted_offset,
        4.,
        2e-13,
    );
    near(
        result.normalized_sse * result.value_scale.powi(2),
        10.,
        2e-12,
    );
    near(result.rmse.unwrap(), 2.5_f64.sqrt(), 2e-13);
    near(result.r_squared.unwrap(), 0.8, 2e-14);
    assert_eq!(result.anchor.time_s, 0.);
    assert_eq!(result.scope.unit, "degC");
    assert_eq!(result.used, frozen);
    assert_eq!(samples, frozen);
}

#[test]
fn source_identity_window_segment_gaps_and_quality_are_not_reconstructed() {
    let source = [
        point(0, -1., Reading::Observed(1.)),
        point(1, 0., Reading::Observed(4.)),
        point(2, 1., Reading::Observed(6.)),
        point(3, 2., Reading::Missing),
        point(4, 3., Reading::Suspect(1000.)),
        point(5, 4., Reading::Derived(-1000.)),
        point(6, 5., Reading::Observed(14.)),
        point(7, 6., Reading::Observed(16.)),
        point(8, 16., Reading::Observed(36.)),
        point(9, 17., Reading::Observed(38.)),
        point(10, 18., Reading::Observed(1000.)),
    ];
    let mut opts = options("mV", 0., 17.);
    opts.max_gap_s = Some(3.);
    let fit = fit_line(&source, opts).unwrap();
    assert_eq!(fit.scope.counts.source, 11);
    assert_eq!(fit.scope.counts.outside_window, 2);
    assert_eq!(fit.scope.counts.observed, 6);
    assert_eq!(fit.scope.counts.missing, 1);
    assert_eq!(fit.scope.counts.suspect, 1);
    assert_eq!(fit.scope.counts.derived, 1);
    assert_eq!(fit.scope.counts.gap_splits, 1);
    assert_eq!(fit.scope.counts.segments, 3);
    assert_eq!(
        fit.used,
        [
            source[1], source[2], source[6], source[7], source[8], source[9]
        ]
    );
    assert_eq!(fit.scope.segments[1].first.source, source[6].source);
    assert_eq!(fit.scope.segments[1].last.source, source[7].source);
    near(slope(fit.slope), 2., 2e-13);
    assert!(fit.rmse.is_none()); // residual indistinguishable from roundoff
    assert!(fit.r_squared.is_none());
}

#[test]
fn utc_offsets_and_a_large_binary_origin_do_not_change_the_relative_fit() {
    let raw = [
        "2026-12-15T08:00:00+08:00",
        "2026-12-15T00:00:01Z",
        "2026-12-14T19:00:03-05:00",
        "2026-12-15T00:00:04+00:00",
    ];
    let dates: Vec<_> = raw.iter().map(|s| parse_timestamp(s).unwrap()).collect();
    let values = [5., 4., 12., 11.];
    let samples = points(&dates.iter().copied().zip(values).collect::<Vec<_>>());
    let mut opt = options("V", dates[0], dates[3]);
    opt.time_axis = TimeAxis::UtcUnixSeconds;
    let fitted = fit_line(&samples, opt).unwrap();
    near(slope(fitted.slope), 2., 2e-13);
    near(
        fitted.anchor.original_baseline + fitted.anchor.fitted_offset,
        4.,
        2e-13,
    );
    assert_eq!(fitted.anchor.time_s, dates[0]);
    assert_eq!(fitted.scope.time_axis, TimeAxis::UtcUnixSeconds);

    let huge = 2_f64.powi(48);
    let ulp = 2_f64.powi(-4);
    let a = 2_f64.powi(40);
    let precise = points(&[
        (a, huge + 3. * ulp),
        (a + 1., huge + 4. * ulp),
        (a + 3., huge + 6. * ulp),
        (a + 4., huge + 7. * ulp),
    ]);
    let fit = fit_line(&precise, options("V", a, a + 4.)).unwrap();
    near(slope(fit.slope), ulp, 2e-14);
    near(fit.anchor.fitted_offset, 0., 2e-15);
    assert!(fit.rmse.is_none());
    assert_eq!(fit.used[1].reading, Reading::Observed(huge + 4. * ulp));
}

#[test]
fn utc_precision_is_not_recovered_by_subtracting_the_epoch() {
    let a = parse_timestamp("9999-01-01T00:00:00Z").unwrap();
    let b = parse_timestamp("9999-01-01T00:00:00.000001Z").unwrap();
    assert_eq!(a, b);
    let input = points(&[(a, 1.), (b, 2.)]);
    let mut opt = options("V", a, a + 1.);
    opt.time_axis = TimeAxis::UtcUnixSeconds;
    let error = fit_line(&input, opt).unwrap_err();
    assert_eq!(error.kind, ProcessingErrorKind::Timeline);
    assert_eq!(error.source, Some(input[1].source));

    let dp = f64::from_bits(a.to_bits() + 2);
    let input = points(&[(a, 1.), (dp, 2.)]);
    let error = fit_line(&input, opt).unwrap_err();
    assert_eq!(error.kind, ProcessingErrorKind::Precision);
    assert_eq!(error.source, Some(input[1].source));

    let a = parse_timestamp("2026-12-15T08:00:00+08:00").unwrap();
    let b = parse_timestamp("2026-12-14T19:00:00-05:00").unwrap();
    assert_eq!(a, b);
    let input = points(&[(a, 0.), (b, 1.)]);
    let error = fit_line(&input, options("V", a, a + 1.)).unwrap_err();
    assert_eq!(error.kind, ProcessingErrorKind::Timeline);
}

#[test]
fn scale_rank_and_cancellation_have_separate_usable_statuses() {
    let exact = points(&[(4., 7.), (6., 10.)]);
    near(
        slope(fit_line(&exact, options("V", 4., 6.)).unwrap().slope),
        1.5,
        1e-14,
    );
    let single = fit_line(&exact, options("V", 5., 6.)).unwrap_err();
    assert_eq!(single.kind, ProcessingErrorKind::Rank);
    assert_eq!(single.source, Some(exact[1].source));

    let flat = points(&[(0., 1e300), (1., 1e300), (3., 1e300)]);
    let flat = fit_line(&flat, options("V", 0., 3.)).unwrap();
    assert_eq!(flat.slope, FitSlope::ConstantRecord);
    assert_eq!(flat.rmse, Some(0.));
    assert!(flat.r_squared.is_none());

    let symmetrical = points(&[(0., 0.), (1., 1.), (2., 1.), (3., 0.)]);
    let fit = fit_line(&symmetrical, options("V", 0., 3.)).unwrap();
    assert_eq!(fit.slope, FitSlope::BelowRoundoff);
    assert!(fit.slope_roundoff_per_s.unwrap() > 0.);
    near(fit.rmse.unwrap(), 0.5, 1e-14);
    near(fit.r_squared.unwrap(), 0., 1e-14);

    let tiny = f64::from_bits(1);
    let degenerate = points(&[(0., 0.), (tiny, 3.), (1e300, 4.)]);
    assert_eq!(
        fit_line(&degenerate, options("V", 0., 1e300))
            .unwrap_err()
            .kind,
        ProcessingErrorKind::Precision
    );
    let over = points(&[(0., 0.), (tiny, 3.)]);
    assert_eq!(
        fit_line(&over, options("V", 0., tiny)).unwrap_err().kind,
        ProcessingErrorKind::Range
    );
    let under = points(&[(0., 0.), (1e300, tiny)]);
    assert_eq!(
        fit_line(&under, options("V", 0., 1e300)).unwrap_err().kind,
        ProcessingErrorKind::Precision
    );

    let same_scale_extreme = points(&[(0., 0.), (1e300, 1e300)]);
    near(
        slope(
            fit_line(&same_scale_extreme, options("V", 0., 1e300))
                .unwrap()
                .slope,
        ),
        1.,
        1e-14,
    );
    let balanced_subnormal = points(&[(0., 0.), (tiny, tiny)]);
    near(
        slope(
            fit_line(&balanced_subnormal, options("V", 0., tiny))
                .unwrap()
                .slope,
        ),
        1.,
        1e-14,
    );
}

#[test]
fn smoothing_emits_only_full_centers_of_true_runs_with_original_anchors() {
    let source = [
        point(0, 0., Reading::Observed(1.)),
        point(1, 1., Reading::Observed(3.)),
        point(2, 4., Reading::Observed(5.)),
        point(3, 5., Reading::Missing),
        point(4, 6., Reading::Suspect(999.)),
        point(5, 7., Reading::Derived(99.)),
        point(6, 8., Reading::Observed(2.)),
        point(7, 9., Reading::Observed(4.)),
        point(8, 10., Reading::Observed(8.)),
        point(9, 100., Reading::Observed(9.)),
        point(10, 101., Reading::Observed(12.)),
        point(11, 103., Reading::Observed(15.)),
    ];
    let mut opts = options("degC", 0., 103.);
    opts.max_gap_s = Some(5.);
    let result = smooth_full_windows(&source, opts, 3).unwrap();
    assert_eq!(result.window_points, 3);
    assert_eq!(result.scope.counts.segments, 3);
    assert_eq!(result.scope.counts.gap_splits, 1);
    assert_eq!(result.points.len(), 3);
    for (i, (&ix, expected)) in [1, 7, 10].iter().zip([3., 14. / 3., 12.]).enumerate() {
        let p = result.points[i];
        near(p.mean, expected, 2e-14);
        assert_eq!(p.center, source[ix]);
        assert_eq!(p.first.source, source[ix - 1].source);
        assert_eq!(p.last.source, source[ix + 1].source);
        assert_eq!(p.segment, i);
    }
    assert_eq!(
        result.points[0].precision,
        MeanPrecision::RecoveredByExactSum
    );
    assert_eq!(result.points[0].correction, None);
    assert_eq!(
        smooth_full_windows(&source, opts, 7).unwrap().points.len(),
        0
    );

    let narrow = options("V", 0., 4.);
    let mut exact = narrow;
    exact.max_gap_s = Some(3.);
    assert_eq!(
        smooth_full_windows(&source, exact, 3).unwrap().points.len(),
        1
    );
    exact.max_gap_s = Some(3_f64.next_down());
    assert_eq!(
        smooth_full_windows(&source, exact, 3).unwrap().points.len(),
        0
    );
    let clipped = options("V", 1., 4.);
    assert!(
        smooth_full_windows(&source, clipped, 3)
            .unwrap()
            .points
            .is_empty()
    );
}

#[test]
fn huge_reading_baseline_retains_center_correction_without_claiming_false_precision() {
    let base = 2_f64.powi(50);
    let u = base.next_up() - base;
    let data = points(&[(0., base), (1., base), (3., base + u)]);
    let result = smooth_full_windows(&data, options("degC", 0., 3.), 3).unwrap();
    assert_eq!(result.points[0].mean.to_bits(), base.to_bits());
    near(result.points[0].correction.unwrap(), u / 3., u * 1e-12);
    assert_eq!(
        result.points[0].precision,
        MeanPrecision::RoundedOrNearCancellation
    );
    let flat = points(&[(0., base), (1., base), (3., base)]);
    let smooth = smooth_full_windows(&flat, options("degC", 0., 3.), 3).unwrap();
    assert_eq!(smooth.points[0].precision, MeanPrecision::ConstantRecord);

    let near_max = points(&[(0., 1e308), (1., 1e308), (2., 1.1e308)]);
    let smooth = smooth_full_windows(&near_max, options("V", 0., 2.), 3).unwrap();
    near(smooth.points[0].mean / 1e308, 31. / 30., 8e-15);
    let overflow = points(&[(0., -f64::MAX), (1., f64::MAX), (2., f64::MAX)]);
    let recovered = smooth_full_windows(&overflow, options("V", 0., 2.), 3).unwrap();
    assert_eq!(
        recovered.points[0].mean.to_bits(),
        (f64::MAX / 3.).to_bits()
    );
    assert_eq!(
        recovered.points[0].precision,
        MeanPrecision::RecoveredByExactSum
    );
}

#[test]
fn unsupported_inputs_are_rejected_with_structured_physical_locations() {
    let mut input = points(&[(0., 1.), (1., 2.), (2., 3.)]);
    let opts = options("V", 0., 2.);
    assert_eq!(
        fit_line(&input, options("invented-unit", 0., 2.))
            .unwrap_err()
            .kind,
        ProcessingErrorKind::Unit
    );
    assert_eq!(
        smooth_full_windows(&input, opts, 4).unwrap_err().kind,
        ProcessingErrorKind::WindowWidth
    );
    let mut invalid = opts;
    invalid.max_gap_s = Some(0.);
    assert_eq!(
        fit_line(&input, invalid).unwrap_err().kind,
        ProcessingErrorKind::Options
    );
    input[1].source = input[0].source;
    let error = fit_line(&input, opts).unwrap_err();
    assert_eq!(error.kind, ProcessingErrorKind::Source);
    assert_eq!(error.source, Some(input[1].source));
    input[1].source.column += 1;
    input[1].reading = Reading::Derived(f64::INFINITY);
    let error = fit_line(&input, opts).unwrap_err();
    assert_eq!(error.kind, ProcessingErrorKind::Reading);
    assert_eq!(error.source, Some(input[1].source));
}

#[test]
fn boundary_retain_every_sample_or_fail_without_a_partial_report() {
    let records: Vec<_> = (0..=MAX_PROCESSING_POINTS)
        .map(|i| point(i, i as f64, Reading::Observed(i as f64 * 2.)))
        .collect();
    let opts = options("V", 0., MAX_PROCESSING_POINTS as f64);
    let cap = fit_line(&records[..MAX_PROCESSING_POINTS], opts).unwrap();
    assert_eq!(cap.used.len(), MAX_PROCESSING_POINTS);
    near(slope(cap.slope), 2., 1e-11);
    let id = cap.used[MAX_PROCESSING_POINTS - 1].source;
    assert_eq!(id, records[MAX_PROCESSING_POINTS - 1].source);
    let smooth = smooth_full_windows(&records[..MAX_PROCESSING_POINTS], opts, 255).unwrap();
    assert_eq!(smooth.points.len(), MAX_PROCESSING_POINTS - 254);
    assert_eq!(smooth.points.last().unwrap().last.source, id);
    assert_eq!(
        fit_line(&records, opts).unwrap_err().kind,
        ProcessingErrorKind::Limit
    );
}

#[test]
fn exact_window_fallback_retains_small_observed_terms_in_every_permutation() {
    let values = [1., 1e20, -1e20];
    for i in 0..3 {
        for j in 0..3 {
            if i == j {
                continue;
            }
            let k = 3 - i - j;
            let data = points(&[(0., values[i]), (1., values[j]), (2., values[k])]);
            let output = smooth_full_windows(&data, options("V", 0., 2.), 3).unwrap();
            let result = output.points[0];
            assert_eq!(result.mean.to_bits(), (1_f64 / 3.).to_bits(), "{i},{j},{k}");
            assert_eq!(result.precision, MeanPrecision::RecoveredByExactSum);
            assert_eq!(result.correction, None);
            assert_eq!(result.center, data[1]);
        }
    }
    let near_capacity: Vec<_> = (0..255)
        .map(|i| (i as f64, if i % 2 == 0 { f64::MAX } else { -f64::MAX }))
        .collect();
    let fits = points(&near_capacity);
    let result = smooth_full_windows(&fits, options("V", 0., 254.), 255).unwrap();
    assert_eq!(result.points[0].mean.to_bits(), (f64::MAX / 255.).to_bits());
    assert_eq!(
        result.points[0].precision,
        MeanPrecision::RecoveredByExactSum
    );
}

#[test]
fn exact_sum_matches_independent_bigint_order_search_oracles() {
    // Independent offline oracle: map input encoding to BigInt in units of
    // 2^-1074; binary-search finite float encodings using multiplication by
    // the integer sample count (no limb division or guard/sticky algorithm).
    // Select nearest representable encoding, ties to even. None is a
    // nonzero exact mean whose magnitude nevertheless rounds to zero.
    let fixtures: &[(&[u64], Option<u64>)] = &[
        (
            &[
                0x4000_0000_0000_0000,
                0x3ff0_0000_0000_0000,
                0x3cb8_0000_0000_0000,
            ],
            Some(0x3ff0_0000_0000_0000),
        ),
        (
            &[
                0x4000_0000_0000_0000,
                0x3ff0_0000_0000_0000,
                0x3cd2_0000_0000_0000,
            ],
            Some(0x3ff0_0000_0000_0002),
        ),
        (
            &[
                0xc000_0000_0000_0000,
                0xbff0_0000_0000_0000,
                0xbcb8_0000_0000_0000,
            ],
            Some(0xbff0_0000_0000_0000),
        ),
        (
            &[
                0xc000_0000_0000_0000,
                0xbff0_0000_0000_0000,
                0xbcd2_0000_0000_0000,
            ],
            Some(0xbff0_0000_0000_0002),
        ),
        (
            &[
                0x7fef_ffff_ffff_ffff,
                0xffef_ffff_ffff_ffff,
                0x3ff0_0000_0000_0000,
            ],
            Some(0x3fd5_5555_5555_5555),
        ),
        (
            &[
                0x7fef_ffff_ffff_ffff,
                0xffef_ffff_ffff_ffff,
                0xbff0_0000_0000_0000,
            ],
            Some(0xbfd5_5555_5555_5555),
        ),
        (
            &[
                0x7fef_ffff_ffff_ffff,
                0x7fef_ffff_ffff_ffff,
                0xffef_ffff_ffff_ffff,
            ],
            Some(0x7fd5_5555_5555_5555),
        ),
        (
            &[
                0xffef_ffff_ffff_ffff,
                0xffef_ffff_ffff_ffff,
                0x7fef_ffff_ffff_ffff,
            ],
            Some(0xffd5_5555_5555_5555),
        ),
        (
            &[
                0x7e37_e43c_8800_759c,
                0x54b2_49ad_2594_c37d,
                0x01a5_6e1f_c2f8_f359,
                0xfe37_e43c_8800_759c,
                0xd4b2_49ad_2594_c37d,
            ],
            Some(0x0181_24e6_3593_f5e1),
        ),
        (
            &[
                0x7e37_e43c_8800_759c,
                0x54b2_49ad_2594_c37d,
                0x81a5_6e1f_c2f8_f359,
                0xfe37_e43c_8800_759c,
                0xd4b2_49ad_2594_c37d,
            ],
            Some(0x8181_24e6_3593_f5e1),
        ),
        (
            &[
                0x4629_3e59_39a0_8cea,
                0x4415_af1d_78b5_8c40,
                0x3ff0_0000_0000_0000,
                0xc415_af1d_78b5_8c40,
                0xc629_3e59_39a0_8cea,
            ],
            Some(0x3fc9_9999_9999_999a),
        ),
        (
            &[
                0xc629_3e59_39a0_8cea,
                0xc415_af1d_78b5_8c40,
                0xbff0_0000_0000_0000,
                0x4415_af1d_78b5_8c40,
                0x4629_3e59_39a0_8cea,
            ],
            Some(0xbfc9_9999_9999_999a),
        ),
        (
            &[
                0x0000_0000_0000_0001,
                0x0000_0000_0000_0000,
                0x0000_0000_0000_0000,
            ],
            None,
        ),
        (
            &[
                0x8000_0000_0000_0001,
                0x0000_0000_0000_0000,
                0x0000_0000_0000_0000,
            ],
            None,
        ),
        (
            &[
                0x0000_0000_0000_0001,
                0x0000_0000_0000_0001,
                0x0000_0000_0000_0000,
            ],
            Some(0x0000_0000_0000_0001),
        ),
        (
            &[
                0x8000_0000_0000_0001,
                0x8000_0000_0000_0001,
                0x0000_0000_0000_0000,
            ],
            Some(0x8000_0000_0000_0001),
        ),
        (
            &[
                0x0000_0000_0000_0001,
                0x8000_0000_0000_0001,
                0x0000_0000_0000_0000,
            ],
            Some(0x0000_0000_0000_0000),
        ),
        (
            &[
                0x0010_0000_0000_0000,
                0x0010_0000_0000_0000,
                0x000f_ffff_ffff_ffff,
            ],
            Some(0x0010_0000_0000_0000),
        ),
        (
            &[
                0x0010_0000_0000_0000,
                0x000f_ffff_ffff_ffff,
                0x000f_ffff_ffff_ffff,
            ],
            Some(0x000f_ffff_ffff_ffff),
        ),
        (
            &[
                0x8010_0000_0000_0000,
                0x8010_0000_0000_0000,
                0x800f_ffff_ffff_ffff,
            ],
            Some(0x8010_0000_0000_0000),
        ),
        (
            &[
                0x8010_0000_0000_0000,
                0x800f_ffff_ffff_ffff,
                0x800f_ffff_ffff_ffff,
            ],
            Some(0x800f_ffff_ffff_ffff),
        ),
        (
            &[
                0x0000_0000_0000_0001,
                0x8000_0000_0000_0001,
                0x0010_0000_0000_0000,
            ],
            Some(0x0005_5555_5555_5555),
        ),
        (
            &[
                0x8000_0000_0000_0001,
                0x0000_0000_0000_0001,
                0x8010_0000_0000_0000,
            ],
            Some(0x8005_5555_5555_5555),
        ),
        (
            &[
                0x39b4_484b_feeb_c2a0,
                0xb9b4_484b_feeb_c2a0,
                0x2704_a872_9fc3_ddb7,
            ],
            Some(0x26eb_8b43_7faf_d249),
        ),
        (
            &[
                0xb9b4_484b_feeb_c2a0,
                0x39b4_484b_feeb_c2a0,
                0xa704_a872_9fc3_ddb7,
            ],
            Some(0xa6eb_8b43_7faf_d249),
        ),
        (
            &[
                0x1df0_713d_62c5_a252,
                0x9df0_713d_62c5_a252,
                0x5e42_d49b_f71a_93d4,
            ],
            Some(0x5e29_1b7a_9ece_1a70),
        ),
        (
            &[
                0x40c6_49cb_5e03_c2c8,
                0x2d38_111f_367f_dd3a,
                0xad38_111f_367f_dd3a,
                0x83b2_fb4c_5500_f8fc,
                0xc0c6_49cb_5e03_c2c8,
            ],
            Some(0x838e_5ee0_8801_8e60),
        ),
        (
            &[
                0x1d01_67f2_9672_bd22,
                0x9d01_67f2_9672_bd22,
                0x11cd_d5e0_c4f6_8b24,
                0xb7c9_e5ca_4242_64f6,
                0xb3e1_fb16_0ccc_8f18,
                0x91cd_d5e0_c4f6_8b24,
                0x37c9_e5ca_4242_64f6,
            ],
            Some(0xb3b4_8cab_7c57_7ef7),
        ),
        (
            &[
                0x0ee6_e891_0d7d_b674,
                0xf56f_f143_ec6c_ebf2,
                0xf1d3_f974_198b_cf68,
                0xb5be_fc8c_1f3d_e0c6,
                0x4aa8_9f98_3615_90c0,
                0x8ee6_e891_0d7d_b674,
                0x756f_f143_ec6c_ebf2,
                0xcaa8_9f98_3615_90c0,
                0x35be_fc8c_1f3d_e0c6,
            ],
            Some(0xf1a1_c14a_c15f_d4ce),
        ),
        (
            &[
                0x3f93_9b9a_d415_15c4,
                0xe9f1_147c_34d1_2ec2,
                0x69f1_147c_34d1_2ec2,
            ],
            Some(0x3f7a_24ce_701c_1d05),
        ),
        (
            &[
                0x7e4b_8632_b3f6_83b8,
                0x89e9_6d7c_32e3_a7aa,
                0x09e9_6d7c_32e3_a7aa,
                0x2240_dce6_0031_e8ec,
                0xfe4b_8632_b3f6_83b8,
            ],
            Some(0x221a_fb09_99e9_74ad),
        ),
        (
            &[
                0x256c_1e73_eb61_a914,
                0x82ed_e141_ccfc_8592,
                0x3e3d_b782_460b_d466,
                0xa56c_1e73_eb61_a914,
                0xc556_21f5_4f01_ac08,
                0xbe3d_b782_460b_d466,
                0x02ed_e141_ccfc_8592,
            ],
            Some(0xc529_4b61_7edd_56e5),
        ),
        (
            &[
                0x26fa_6007_3fc3_7bb0,
                0x3320_61cf_6f8b_f062,
                0x1d00_4b5f_4548_7064,
                0xbc92_4caf_f0e2_4858,
                0xb320_61cf_6f8b_f062,
                0xa328_64c8_b378_4c36,
                0x2328_64c8_b378_4c36,
                0xa6fa_6007_3fc3_7bb0,
                0x9d00_4b5f_4548_7064,
            ],
            Some(0xbc60_442a_9d3a_eaf9),
        ),
        (
            &[
                0x6e6c_65c1_045c_6f32,
                0xa5bc_d466_42ee_6bb4,
                0xee6c_65c1_045c_6f32,
            ],
            Some(0xa5a3_3844_2c9e_f278),
        ),
        (
            &[
                0x5d77_bed2_fea1_a61a,
                0xe3c5_9c94_65a0_2cdc,
                0x424e_2b95_830d_58a8,
                0xc24e_2b95_830d_58a8,
                0xdd77_bed2_fea1_a61a,
            ],
            Some(0xe3a1_4a10_514c_f0b0),
        ),
        (
            &[
                0x5102_d806_04b8_9b04,
                0xc430_2274_708b_0202,
                0x4430_2274_708b_0202,
                0xd102_d806_04b8_9b04,
                0x5f1e_a9fa_2237_dcf8,
                0xbd35_70fe_2cbd_37d6,
                0x3d35_70fe_2cbd_37d6,
            ],
            Some(0x5ef1_85b3_8144_7e45),
        ),
        (
            &[
                0x1a08_9f49_d3af_aba6,
                0x242b_6290_ba4b_fe54,
                0xf78d_e5fe_6674_a8d2,
                0xa42b_6290_ba4b_fe54,
                0x778d_e5fe_6674_a8d2,
                0x9a08_9f49_d3af_aba6,
                0x33c3_1381_5058_faa0,
                0xe5a6_ea29_6e56_d548,
                0xb3c3_1381_5058_faa0,
            ],
            Some(0xe574_5e5d_b769_a124),
        ),
        (
            &[
                0x51d5_59b3_35b6_63a2,
                0xd1d5_59b3_35b6_63a2,
                0x2107_a142_f28d_95a4,
            ],
            Some(0x20ef_81ae_98bc_c785),
        ),
        (
            &[
                0x53f3_31ad_5ae8_d88a,
                0xd3f3_31ad_5ae8_d88a,
                0x3093_1b30_da9f_4198,
                0x6774_f386_1c12_c4cc,
                0xb093_1b30_da9f_4198,
            ],
            Some(0x6750_c2d1_b00f_03d6),
        ),
        (
            &[
                0x2e98_1143_9b2d_3272,
                0x4d15_cc0c_eba2_60f4,
                0x39c5_dd8d_d355_8f46,
                0xcd15_cc0c_eba2_60f4,
                0xae98_1143_9b2d_3272,
                0xb9c5_dd8d_d355_8f46,
                0x8455_089d_fd86_21e8,
            ],
            Some(0x8428_09d9_21bd_dd9b),
        ),
        (
            &[
                0x17a6_14e6_3ccd_0d90,
                0x83da_636d_90f6_1542,
                0x03da_636d_90f6_1542,
                0xe7bb_f930_e0c0_7638,
                0x3d98_ba01_dea2_ff16,
                0xdafa_0b0f_e2ef_6044,
                0xbd98_ba01_dea2_ff16,
                0x97a6_14e6_3ccd_0d90,
                0x5afa_0b0f_e2ef_6044,
            ],
            Some(0xe788_dd80_c7c7_8587),
        ),
        (
            &[
                0x08f6_c941_1e6e_0c12,
                0x0661_dccf_6519_9394,
                0x88f6_c941_1e6e_0c12,
            ],
            Some(0x0647_d114_86cc_c4c5),
        ),
        (
            &[
                0xbc60_6914_3590_b0bc,
                0xa6be_8876_6228_3efa,
                0x26be_8876_6228_3efa,
                0x898c_b182_5143_3e88,
                0x098c_b182_5143_3e88,
            ],
            Some(0xbc3a_41b9_ef4d_e793),
        ),
        (
            &[
                0x640f_40f9_2832_16e2,
                0x182f_c216_9e05_fae4,
                0x4fe9_af9e_2f43_7ad8,
                0x982f_c216_9e05_fae4,
                0x1696_4d0b_6c13_dab6,
                0xe40f_40f9_2832_16e2,
                0x9696_4d0b_6c13_dab6,
            ],
            Some(0x4fbd_5afd_ecdf_67d2),
        ),
        (
            &[
                0x04dd_7168_401f_35b2,
                0x84dd_7168_401f_35b2,
                0x5cf9_155e_d956_b480,
                0xa5c5_4dc8_5851_4686,
                0x25c5_4dc8_5851_4686,
                0xae84_3491_a8d9_9634,
                0xa5e6_f491_be36_2b28,
                0xdcf9_155e_d956_b480,
                0x2e84_3491_a8d9_9634,
            ],
            Some(0xa5b4_679d_fe69_09eb),
        ),
    ];
    for (vector, &(encoding, expected)) in fixtures.iter().enumerate() {
        let samples: Vec<_> = encoding
            .iter()
            .map(|&v| f64::from_bits(v))
            .enumerate()
            .map(|(i, v)| (i as f64, v))
            .collect();
        let data = points(&samples);
        let opts = options("V", 0., (data.len() - 1) as f64);
        let mean = smooth_full_windows(&data, opts, data.len());
        if let Some(expected) = expected {
            let mean = mean.unwrap_or_else(|err| panic!("oracle case {vector}: {err}"));
            assert_eq!(
                mean.points[0].mean.to_bits(),
                expected,
                "oracle case {vector}"
            );
            assert_eq!(
                mean.points[0].precision,
                MeanPrecision::RecoveredByExactSum,
                "oracle case {vector} must exercise fallback"
            );
        } else {
            let error = mean.unwrap_err();
            assert_eq!(
                error.kind,
                ProcessingErrorKind::Precision,
                "oracle case {vector}"
            );
            assert_eq!(error.source, Some(data[samples.len() / 2].source));
        }
    }
}
