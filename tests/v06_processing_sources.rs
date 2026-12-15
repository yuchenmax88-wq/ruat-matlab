use ruat::data::{
    ColumnMapping, CsvReader, ErrorKind, MappedFormat, TimeAxis, analyze_mapped,
    processing::{FitSlope, MAX_PROCESSING_POINTS, Reading, SourceCell},
    processing_source::{self as source, AuthoredAxis, ExcelSystem, Origin, WorkbookSelection},
};
use std::io::Cursor;

const START: f64 = 1_797_206_400.0; // 2026-12-14T00:00:00Z, verified through actual calendar input below.

fn check_common(series: &source::OriginalSeries, t0: f64, physical_row: u64, tx: usize, vy: usize) {
    assert_eq!(series.unit, "V");
    assert_eq!(series.samples().len(), 14);
    for (i, row) in series.samples().iter().enumerate() {
        let key = physical_row + i as u64;
        assert_eq!(
            row.time_cell,
            SourceCell {
                row: key,
                column: tx
            }
        );
        assert_eq!(
            row.measurement.source,
            SourceCell {
                row: key,
                column: vy
            }
        );
        assert_eq!(row.measurement.time_s, t0 + i as f64);
        if i == 5 || i == 10 {
            assert_eq!(row.measurement.reading, Reading::Missing);
            assert!(row.original_measurement.is_none());
        } else {
            assert_eq!(
                row.measurement.reading,
                Reading::Observed((i * 3 + 2) as f64)
            );
        }
    }
    let fit = series.fit(t0, t0 + 13., Some(1.5)).unwrap();
    let FitSlope::Resolved(v) = fit.slope else {
        panic!("{:?}", fit.slope)
    };
    assert!((v - 3.).abs() < 1e-13);
    assert_eq!(
        (
            fit.scope.counts.observed,
            fit.scope.counts.missing,
            fit.scope.counts.segments
        ),
        (12, 2, 3)
    );
    let smooth = series.smooth(t0, t0 + 13., Some(1.5), 3).unwrap();
    let centers = [1, 2, 3, 7, 8, 12];
    assert_eq!(smooth.points.len(), centers.len());
    for (m, i) in smooth.points.iter().zip(centers) {
        assert_eq!(m.center.source.row, physical_row + i as u64);
        assert_eq!(m.center.time_s, t0 + i as f64);
        assert_eq!(m.mean, (i * 3 + 2) as f64);
        assert_eq!(m.first.source.row, m.center.source.row - 1);
        assert_eq!(m.last.source.row, m.center.source.row + 1);
    }
}

fn y(i: usize) -> String {
    if i == 5 || i == 10 {
        String::new()
    } else {
        (i * 3 + 2).to_string()
    }
}

#[test]
fn both_delimiters_retain_exact_physical_columns_and_true_gaps() {
    let mut csv = String::from("time_s,X[A],Y[V]\n");
    let mut txt = String::from("\"说明\"\t\"Y\"\t\"时间\"\n");
    for i in 0..14 {
        csv.push_str(&format!("{i},8,{}\n", y(i)));
        let stamp = if i % 2 == 0 {
            format!("2026-12-14T00:00:{i:02}Z")
        } else {
            format!("2026-12-14T08:00:{i:02}")
        };
        txt.push_str(&format!("\"含;符号\"\t\"{}\"\t{stamp}\n", y(i)));
    }
    let a = source::canonical(Cursor::new(csv), 3).unwrap();
    check_common(&a, 0., 2, 1, 3);
    assert_eq!(a.time_axis, TimeAxis::Seconds);
    assert!(matches!(a.origin,Origin::CanonicalCsv{measurement} if measurement=="Y"));
    let fmt = MappedFormat::parse("tab", "header").unwrap();
    let witness = ruat::data::inspect_columns(Cursor::new(&txt), fmt)
        .unwrap()
        .witness;
    let mapping =
        ColumnMapping::new(fmt, 3, 2, "V", "timestamp", "+08:00", Some(&witness)).unwrap();
    let b = source::mapped_text(Cursor::new(txt), &mapping).unwrap();
    assert_eq!(
        ruat::data::parse_timestamp("2026-12-14T00:00:00Z").unwrap(),
        START
    );
    check_common(&b, START, 2, 3, 2);
    assert_eq!(b.time_axis, TimeAxis::UtcUnixSeconds);
    assert_eq!(b.default_offset.as_deref(), Some("+08:00"));
    assert_eq!(
        b.samples()[0].authored_axis,
        AuthoredAxis::TimestampWithOffset
    );
    assert_eq!(
        b.samples()[1].authored_axis,
        AuthoredAxis::TimestampDefaultOffset
    );
    assert_eq!(b.samples()[1].original_time, "2026-12-14T08:00:01");
    assert!(
        matches!(b.origin,Origin::MappedText{time_label,measurement_label,layout_witness} if time_label=="时间" && measurement_label=="Y" && layout_witness==witness)
    );
}

#[test]
fn preserves_signed_zero_minimum_subnormal_and_old_plot_policy() {
    let a = source::canonical(
        Cursor::new(b"time_s,U[V]\n-0.0e999,-0.0e999\n5e-324,5e-324\n2,\n"),
        2,
    )
    .unwrap();
    assert_eq!(
        a.samples()[0].measurement.time_s.to_bits(),
        (-0.0_f64).to_bits()
    );
    let Reading::Observed(z) = a.samples()[0].measurement.reading else {
        panic!()
    };
    let Reading::Observed(sub) = a.samples()[1].measurement.reading else {
        panic!()
    };
    assert_eq!(z.to_bits(), (-0.0_f64).to_bits());
    assert_eq!(sub.to_bits(), 1);
    assert_eq!(a.samples()[1].measurement.time_s.to_bits(), 1);
    assert_eq!(
        a.samples()[0].original_measurement.as_deref(),
        Some("-0.0e999")
    );
    let c = b"time_s,U[V]\n1e-9999,1e-9999\n1,2\n";
    let mut old = CsvReader::new(Cursor::new(c)).unwrap();
    let good = old.next_row().unwrap().unwrap();
    assert_eq!((good.time_s, good.values[0]), (0., Some(0.)));
    let bad = source::canonical(Cursor::new(c), 2).unwrap_err();
    assert_eq!(
        (bad.kind, bad.line, bad.field),
        (ErrorKind::SampleUnderflow, Some(2), Some(1))
    );
    let m = ColumnMapping::new(
        MappedFormat::parse("semicolon", "no-header").unwrap(),
        2,
        1,
        "V",
        "seconds",
        "none",
        None,
    )
    .unwrap();
    let mapped = "\"-1e-9999\";-0;aux\n2;1;aux\n";
    assert!(
        analyze_mapped(
            Cursor::new(mapped),
            ruat::data::Window::new(0., 1., 1).unwrap(),
            &m
        )
        .is_ok()
    );
    let bad = source::mapped_text(Cursor::new(mapped), &m).unwrap_err();
    assert_eq!(
        (bad.kind, bad.line, bad.field),
        (ErrorKind::SampleUnderflow, Some(1), Some(1))
    );
    let b = source::mapped_text(Cursor::new("-0;0e-500;aux\n5e-324;5e-324;aux\n"), &m).unwrap();
    let Reading::Observed(z) = b.samples()[0].measurement.reading else {
        panic!()
    };
    let Reading::Observed(sub) = b.samples()[1].measurement.reading else {
        panic!()
    };
    assert_eq!(b.samples()[0].time_cell.row, 1);
    assert_eq!(z.to_bits(), (-0.0_f64).to_bits());
    assert_eq!(sub.to_bits(), 1);
}

#[test]
fn limits_layout_bad_clocks_and_strict_physical_errors_have_no_partial_output() {
    let mut input = String::from("time_s,U[V]\n");
    for x in 0..MAX_PROCESSING_POINTS {
        input.push_str(&format!("{x},{x}\n"));
    }
    assert_eq!(
        source::canonical(Cursor::new(&input), 2)
            .unwrap()
            .samples()
            .len(),
        4096
    );
    input.push_str("4096,1\n");
    let cap = source::canonical(Cursor::new(&input), 2).unwrap_err();
    assert_eq!((cap.kind, cap.line), (ErrorKind::RowLimit, Some(4098)));
    let fmt = MappedFormat::parse("tab", "header").unwrap();
    let mapping =
        ColumnMapping::new(fmt, 2, 1, "V", "timestamp", "source", Some("61.62.")).unwrap();
    assert_eq!(
        source::mapped_text(Cursor::new("wrong\tb\n1\tbad\n"), &mapping)
            .unwrap_err()
            .kind,
        ErrorKind::MappedChanged
    );
    let err =
        source::mapped_text(Cursor::new("a\tb\n1\t2026-12-14T00:00:00\n"), &mapping).unwrap_err();
    assert_eq!(
        (err.kind, err.line, err.field),
        (ErrorKind::Timestamp, Some(2), Some(2))
    );
    let err = source::canonical(Cursor::new("time_s,U[V]\n0,0\n0,1\n"), 2).unwrap_err();
    assert_eq!(
        (err.kind, err.line, err.field),
        (ErrorKind::Timeline, Some(3), Some(1))
    );
    let empty = source::canonical(Cursor::new("time_s,U[V]\n"), 2).unwrap_err();
    assert_eq!(empty.kind, ErrorKind::Empty);
}

fn book() -> WorkbookSelection {
    WorkbookSelection {
        sha256: "a".repeat(64),
        sheet: "试验页".into(),
        row_first: 5,
        row_last: 18,
        col_first: 3,
        col_last: 6,
        time_column: 6,
        measurement_column: 3,
        unit: "V".into(),
        date_system: ExcelSystem::Y1904,
        serial_fixed_offset: None,
    }
}

#[test]
fn workbook_handoff_requires_exact_shape_and_explicit_calendar_not_interpretation() {
    let row = (0..14)
        .map(|i| format!("{i}\t{i}\t{}\n", y(i)))
        .collect::<String>();
    let a = source::frozen_workbook(Cursor::new(&row), book()).unwrap();
    check_common(&a, 0., 5, 6, 3);
    assert!(
        matches!(a.origin,Origin::Workbook(w) if w.range()=="C5:F18" && w.sheet=="试验页" && w.date_system==ExcelSystem::Y1904)
    );
    assert_eq!(
        source::frozen_workbook(Cursor::new(&(row + "14\t14\t1\n")), book())
            .unwrap_err()
            .line,
        Some(19)
    );
    let mut serial = book();
    serial.row_last = 5;
    serial.date_system = ExcelSystem::Y1900;
    serial.serial_fixed_offset = Some("Z".into());
    let bogus = source::frozen_workbook(
        Cursor::new("60\t1900-02-28T00:00:00.000000Z\t1\n"),
        serial.clone(),
    )
    .unwrap_err();
    assert_eq!(bogus.kind, ErrorKind::SampleSource);
    let good =
        source::frozen_workbook(Cursor::new("61\t1900-03-01T00:00:00.000000Z\t-0\n"), serial)
            .unwrap();
    assert_eq!(good.samples()[0].original_time, "61");
    assert_eq!(
        good.samples()[0].authored_axis,
        AuthoredAxis::ExcelSerialDays
    );
    assert_eq!(
        good.samples()[0].measurement.time_s,
        ruat::data::parse_timestamp("1900-03-01T00:00:00Z").unwrap()
    );
}
