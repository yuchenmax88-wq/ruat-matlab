use ruat::data::{CsvReader, ErrorKind, MAX_LINE_BYTES, MAX_ROWS, Sample, Window, analyze};
use std::io::{BufReader, Cursor, Read};

fn close(actual: f64, expected: f64, atol: f64) {
    assert!(
        (actual - expected).abs() <= atol,
        "got {actual}, expected {expected}"
    );
}

#[test]
fn irregular_timeline_retains_both_peaks_and_gap_free_integrals() {
    let source = "\u{feff}time_s,T10[degC],T25[°C]\r\n\
                  0,3,\r\n0.1,-7,\r\n0.2,12,\r\n2.8,,\r\n4,4,";
    let read = || BufReader::with_capacity(3, Cursor::new(source));
    let report = analyze(read(), Window::new(0., 4., 2).unwrap()).unwrap();
    assert_eq!(
        (report.rows, report.first_time_s, report.last_time_s),
        (5, 0., 4.)
    );
    let t = &report.series[0];
    assert_eq!((&*t.channel.name, &*t.channel.unit), ("T10", "degC"));
    assert_eq!((t.statistics.valid, t.statistics.missing), (4, 1));
    close(t.statistics.mean.unwrap(), 3., 1e-14);
    close(
        t.statistics.population_stddev.unwrap(),
        45.5_f64.sqrt(),
        1e-14,
    );
    close(t.statistics.integral.unwrap(), 0.05, 1e-14);
    close(t.statistics.covered_s, 0.2, 1e-14);
    assert_eq!(
        t.envelope[0].min,
        Some(Sample {
            time_s: 0.1,
            value: -7.
        })
    );
    assert_eq!(
        t.envelope[0].max,
        Some(Sample {
            time_s: 0.2,
            value: 12.
        })
    );
    assert_eq!((t.envelope[1].valid, t.envelope[1].missing), (1, 1));
    assert_eq!(t.envelope[1].max.unwrap().time_s, 4.);
    let absent = &report.series[1].statistics;
    assert_eq!((absent.valid, absent.missing), (0, 5));
    assert!(absent.mean.is_none() && absent.integral.is_none());

    let mut text = Vec::new();
    report.write_json(&mut text).unwrap();
    let text = String::from_utf8(text).unwrap();
    assert!(text.contains(r#""max":{"time_s":0.2,"value":12}"#));
    assert!(text.contains(r#""mean":null"#));
    let zoom = analyze(read(), Window::new(1., 4., 5).unwrap()).unwrap();
    assert_eq!(zoom.series[0].statistics, t.statistics);
    assert_eq!(
        zoom.series[0].envelope.iter().map(|b| b.valid).sum::<u64>(),
        1
    );
}

#[test]
fn exact_output_boundaries_use_actual_time_and_keep_earliest_ties() {
    let input = "time_s,x[V]\n-1,2\n0,2\n1,7\n2,7\n9,3\n10,4\n";
    let w = Window::new(0., 10., 5).unwrap();
    let report = analyze(Cursor::new(input), w).unwrap();
    let s = &report.series[0];
    assert_eq!(s.statistics.min.unwrap().time_s, -1.);
    assert_eq!(s.statistics.max.unwrap().time_s, 1.);
    assert_eq!(
        s.envelope.iter().map(|b| b.valid).collect::<Vec<_>>(),
        [2, 1, 0, 0, 2]
    );
    assert_eq!(s.envelope[1].max.unwrap().time_s, 2.);
    assert_eq!(s.envelope[4].max.unwrap().time_s, 10.);
}

#[test]
fn reader_reports_corruption_without_returning_a_partial_success() {
    for (raw, expected, field) in [
        ("0,1\n0,2", ErrorKind::Timeline, 1),
        ("0,1\n-2,2", ErrorKind::Timeline, 1),
        ("0,1\n1", ErrorKind::Columns, 2),
        ("0,1\n1,2,3", ErrorKind::Columns, 3),
        ("0,1\n1,NaN", ErrorKind::Number, 2),
        ("0,1\n1,inf", ErrorKind::Number, 2),
        ("0,1\n1,\"2\"", ErrorKind::Number, 2),
    ] {
        let text = format!("time_s,x[V]\n{raw}");
        let mut reader = CsvReader::new(Cursor::new(text)).ok().unwrap();
        assert_eq!(reader.next_row().unwrap().unwrap().values, [Some(1.)]);
        let error = reader.next_row().unwrap_err();
        assert_eq!(
            (error.kind, error.line, error.field),
            (expected, Some(3), Some(field))
        );
        assert_eq!(reader.next_row().unwrap_err().kind, ErrorKind::Stopped);
    }
    for header in ["x[V]", "time_s,x[V],x[A]", "time_s,x[nonsense]", "time_s"] {
        assert_eq!(
            CsvReader::new(Cursor::new(header)).err().unwrap().kind,
            ErrorKind::Header
        );
    }
    let bad_utf8 = b"time_s,x[V]\n0,1\n1,\xFF";
    let err = analyze(Cursor::new(bad_utf8), Window::new(0., 2., 2).unwrap()).unwrap_err();
    assert_eq!((err.kind, err.line), (ErrorKind::Utf8, Some(3)));
}

#[test]
fn input_and_output_memory_are_bounded_and_metric_overflow_is_reported() {
    let h = Cursor::new(b"time_s,x[V]\n".as_slice());
    let long_row = std::io::repeat(b'1').take((MAX_LINE_BYTES + 1024) as u64);
    let mut reader = CsvReader::new(BufReader::with_capacity(19, h.chain(long_row)))
        .ok()
        .unwrap();
    let error = reader.next_row().unwrap_err();
    assert_eq!((error.kind, error.line), (ErrorKind::LineLimit, Some(2)));

    let input = "time_s,x[V]\n0,1\n1,2\n2,3";
    let mut reader = CsvReader::with_row_limit(Cursor::new(input), 2)
        .ok()
        .unwrap();
    for n in [0., 1.] {
        assert_eq!(reader.next_row().unwrap().unwrap().time_s, n);
    }
    assert_eq!(reader.next_row().unwrap_err().kind, ErrorKind::RowLimit);

    assert_eq!(
        Window::new(f64::NAN, 1., 5).unwrap_err().kind,
        ErrorKind::Window
    );
    let fields = (0..32)
        .map(|n| format!("T{n}[K]"))
        .collect::<Vec<_>>()
        .join(",");
    let header = format!("time_s,{fields}\n");
    assert_eq!(
        analyze(Cursor::new(header), Window::new(0., 1., 4096).unwrap())
            .unwrap_err()
            .kind,
        ErrorKind::PlotBudget
    );
    assert_eq!(
        analyze(
            Cursor::new("time_s,x[V]\n"),
            Window::new(0., 2., 1).unwrap()
        )
        .unwrap_err()
        .kind,
        ErrorKind::Empty
    );
    let error = analyze(
        Cursor::new("time_s,x[V]\n0,1e308\n1,-1e308"),
        Window::new(0., 1., 1).unwrap(),
    )
    .unwrap_err();
    assert_eq!(
        (error.kind, error.line, error.field),
        (ErrorKind::MetricRange, Some(3), Some(2))
    );
}

struct Synthetic {
    next: u64,
    offset: usize,
    chunk: String,
}

impl Read for Synthetic {
    fn read(&mut self, destination: &mut [u8]) -> std::io::Result<usize> {
        use std::fmt::Write as _;
        if self.offset == self.chunk.len() {
            self.chunk.clear();
            self.offset = 0;
            let end = (self.next + 2048).min(MAX_ROWS);
            for i in self.next..end {
                writeln!(self.chunk, "{i},{i}").unwrap();
            }
            self.next = end;
        }
        let n = destination.len().min(self.chunk.len() - self.offset);
        destination[..n].copy_from_slice(&self.chunk.as_bytes()[self.offset..self.offset + n]);
        self.offset += n;
        Ok(n)
    }
}

#[test]
#[ignore = "run explicitly in a release build; generates and reads 10 million rows"]
fn ten_million_synthetic_points_with_analytic_reference() {
    let seconds = (MAX_ROWS - 1) as f64;
    let input = Synthetic {
        next: 0,
        offset: 0,
        chunk: "time_s,ramp[V]\n".into(),
    };
    let start = std::time::Instant::now();
    let report = analyze(
        BufReader::new(input),
        Window::new(0., seconds, 1024).unwrap(),
    )
    .unwrap();
    let elapsed = start.elapsed();
    let stats = &report.series[0].statistics;
    assert_eq!(report.rows, 10_000_000);
    assert_eq!((stats.valid, stats.missing), (MAX_ROWS, 0));
    assert_eq!(
        stats.max.unwrap(),
        Sample {
            time_s: seconds,
            value: seconds
        }
    );
    assert_eq!(stats.mean.unwrap(), 0.5 * seconds);
    assert_eq!(stats.integral.unwrap(), 0.5 * seconds * seconds);
    let n = MAX_ROWS as f64;
    close(
        stats.population_stddev.unwrap(),
        ((n * n - 1.) / 12.).sqrt(),
        1e-6,
    );
    println!(
        "{} memory-generated CSV rows, 1024 bins, elapsed {elapsed:?}",
        report.rows
    );
}
