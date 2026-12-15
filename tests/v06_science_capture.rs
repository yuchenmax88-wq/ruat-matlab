use ruat::data::{
    LegacyFiber, MAX_SCIENCE_CAPTURE_BYTES, MAX_SCIENCE_CAPTURE_INPUT, Origin, ProjectionOptions,
    ScienceCapture, ScienceCaptureOptions,
};
use std::io::Cursor;

const WIDE: &[u8] = include_bytes!("v06_legacy_native_wide.csv");

fn config<'a>(first_row: usize, last_row: usize) -> ScienceCaptureOptions<'a> {
    ScienceCaptureOptions {
        first_row,
        last_row,
        default_offset: Some("+08:00"),
        unit: "degC",
        projection: ProjectionOptions {
            max_gap_s: Some(6.),
            accepted_range: Some((0., 100.)),
        },
    }
}

fn result_code<T>(result: ruat::Result<T>, prefix: &str) {
    match result {
        Ok(_) => panic!("unexpected successful capture: {prefix}"),
        Err(error) => assert!(error.starts_with(prefix), "{error}"),
    }
}

fn records(b: &[u8]) -> Vec<&[u8]> {
    b.split_inclusive(|&x| x == b'\n').collect()
}

fn patch(frame: &[u8], a: &str, b: &str) -> Vec<u8> {
    let raw = std::str::from_utf8(frame).unwrap();
    assert_eq!(raw.matches(a).count(), 1, "patch test target");
    raw.replacen(a, b, 1).into_bytes()
}

fn with_payload(frame: &[u8], headers: &[u8], rows: &[u8]) -> Vec<u8> {
    let raw = std::str::from_utf8(frame).unwrap();
    let (meta, _) = raw.split_once("\n\n").unwrap();
    let mut out = Vec::new();
    for line in meta.lines() {
        let line = if line.starts_with("headers ") {
            format!("headers {}", headers.len())
        } else if line.starts_with("selected ") {
            format!("selected {}", rows.len())
        } else {
            line.into()
        };
        out.extend_from_slice(line.as_bytes());
        out.push(b'\n');
    }
    out.push(b'\n');
    out.extend_from_slice(headers);
    out.extend_from_slice(rows);
    out
}

#[test]
fn wide_59_by_4_replays_with_exact_provenance() {
    let requested = config(10, 68);
    let capture = ScienceCapture::capture(WIDE, requested).unwrap();
    let raw = records(WIDE);
    assert_eq!(capture.header_bytes(), raw[..3].concat());
    assert_eq!(capture.selected_bytes(), raw[9..68].concat());
    assert_eq!(capture.options(), requested);
    let encoded = capture.encode();
    assert!(
        !encoded
            .windows(b"excluded-row".len())
            .any(|s| s == b"excluded-row")
    );
    let loaded = ScienceCapture::decode(&encoded).unwrap();
    assert_eq!(loaded.encode(), encoded);
    let (fiber, result) = loaded.replay().unwrap();
    let independent = LegacyFiber::read(Cursor::new(WIDE), 10, 68, Some("+08:00"), "degC").unwrap();
    let oracle = independent.project(None, requested.projection).unwrap();
    assert_eq!(result, oracle);
    assert_eq!(fiber.observations(), independent.observations());
    assert_eq!(fiber.timestamp_sources(), independent.timestamp_sources());
    assert_eq!(
        result.times_s,
        [1797263998., 1797264000., 1797264003., 1797264005.]
    );
    assert_eq!(
        fiber
            .timestamp_sources()
            .iter()
            .map(|x| x.used_default_offset)
            .collect::<Vec<_>>(),
        [true, false, false, true]
    );
    assert_eq!(result.series.len(), 59);
    let mut tally = [0; 4];
    for (view, raw) in result.series.iter().zip(&oracle.series) {
        assert_eq!(view.unit, "degC");
        for (a, b) in view.cells.iter().zip(&raw.cells) {
            tally[match a.origin {
                Origin::Observed => 0,
                Origin::Suspect => 1,
                Origin::Linear { .. } => 2,
                Origin::Missing => 3,
                Origin::Unsampled => panic!("fabricated time"),
            }] += 1;
            assert!(a.has_source_row);
            assert_eq!(a.original.map(f64::to_bits), b.original.map(f64::to_bits));
            assert_eq!(a.value.map(f64::to_bits), b.value.map(f64::to_bits));
        }
    }
    assert_eq!(tally, [229, 1, 1, 5]);
    let row = |i| {
        result
            .series
            .iter()
            .find(|s| s.source_row == Some(i))
            .unwrap()
    };
    let linear = row(20).cells[1];
    assert_eq!(linear.original, None);
    assert_eq!(linear.value, Some(32.));
    assert_eq!(
        linear.origin,
        Origin::Linear {
            left_s: 1797263998.,
            right_s: 1797264003.
        }
    );
    assert_eq!(row(30).cells[2].original, Some(400.));
    assert_eq!(row(30).cells[2].origin, Origin::Suspect);
    assert_eq!(row(40).cells[0].value, None);
    assert_eq!(
        row(50).cells[0].value.map(f64::to_bits),
        Some(1e-35_f64.to_bits())
    );
}

#[test]
fn excluded_rows_before_and_after_are_neither_saved_nor_parsed() {
    let b = records(WIDE);
    let baseline = ScienceCapture::capture(WIDE, config(10, 68))
        .unwrap()
        .encode();
    let mut bytes = b[..3].concat();
    for _ in 4..=9 {
        bytes.extend_from_slice(
            b"\xff\0PRIVATE C:\\another\\personal,looks like a bad CSV quote\"\n",
        );
    }
    bytes.extend_from_slice(&b[9..68].concat());
    bytes.extend_from_slice(b"LAST-SECRET,malformed\"\xff");
    let changed = ScienceCapture::capture(&bytes, config(10, 68))
        .unwrap()
        .encode();
    assert_eq!(baseline, changed);
    assert!(!changed.windows(7).any(|b| b == b"PRIVATE"));
    assert!(!changed.windows(11).any(|b| b == b"LAST-SECRET"));
}

#[test]
fn a_headers_are_literal_utf8_and_source_only_validates_offsets() {
    let h = "\u{feff}\"C:\\\\label,not a path\",\"a,b\",\"quote \"\"B\"\"\"\r\nignoredA2,2026-12-15,2026-12-15\r\nignoredA3,00:00:00Z,08:00:01+08:00\r\n";
    let body = b"2,\" -0 \",  \r\n1,\"1.25\",\"5e-324\"";
    let raw = [h.as_bytes(), body].concat();
    let mut o = config(4, 5);
    o.default_offset = None;
    o.projection = ProjectionOptions {
        max_gap_s: None,
        accepted_range: Some((-0., 2.)),
    };
    let packed = ScienceCapture::capture(&raw, o).unwrap();
    assert_eq!(packed.header_bytes(), h.as_bytes());
    assert_eq!(packed.selected_bytes(), body);
    let closed = ScienceCapture::decode(&packed.encode()).unwrap();
    let (fiber, grid) = closed.replay().unwrap();
    assert_eq!(fiber.observations()[0].label, "a,b");
    assert_eq!(fiber.observations()[1].label, "quote \"B\"");
    assert!(
        fiber
            .timestamp_sources()
            .iter()
            .all(|x| !x.used_default_offset)
    );
    assert_eq!(
        closed
            .options()
            .projection
            .accepted_range
            .unwrap()
            .0
            .to_bits(),
        (-0_f64).to_bits()
    );
    assert_eq!(
        grid.series[1].cells[0].original.unwrap().to_bits(),
        (-0_f64).to_bits()
    );
    assert_eq!(grid.series[1].cells[1].original, None);
    assert_eq!(grid.series[0].cells[1].original.unwrap().to_bits(), 1);
    let no_zone = raw.windows(9).position(|x| x == b"00:00:00Z").unwrap() + 8;
    let mut missing = raw;
    missing.remove(no_zone);
    result_code(ScienceCapture::capture(&missing, o), "P_SCIENCE_DATA");
}

#[test]
fn capture_rejects_incomplete_or_inconsistent_framing() {
    let data = ScienceCapture::capture(WIDE, config(10, 68))
        .unwrap()
        .encode();
    result_code(
        ScienceCapture::decode(&patch(&data, "capture 1\n", "capture 2\n")),
        "P_SCIENCE_VERSION",
    );
    result_code(
        ScienceCapture::decode(&patch(&data, "rows 10 68\n", "rows 010 68\n")),
        "P_SCIENCE_FRAME",
    );
    result_code(
        ScienceCapture::decode(&patch(&data, "rows 10 68\n", "rows 10 69\n")),
        "P_SCIENCE_ROWS",
    );
    result_code(
        ScienceCapture::decode(&patch(&data, "rows 10 68\n", "rows 4 99999999\n")),
        "P_SCIENCE_ROWS",
    );
    result_code(
        ScienceCapture::decode(&patch(&data, "headers ", "new-field ")),
        "P_SCIENCE_FRAME",
    );
    result_code(
        ScienceCapture::decode(&patch(&data, "rows 10 68\n", "rows 10 68\nrows 10 68\n")),
        "P_SCIENCE_FRAME",
    );
    result_code(
        ScienceCapture::decode(&patch(
            &data,
            "rows 10 68\n",
            "rows 9999999999999999999999999999 68\n",
        )),
        "P_SCIENCE_FRAME",
    );
    let mut suffix = data.clone();
    suffix.push(0);
    result_code(ScienceCapture::decode(&suffix), "P_SCIENCE_FRAME");
    result_code(
        ScienceCapture::decode(&data[..data.len() - 1]),
        "P_SCIENCE_FRAME",
    );
    let cap = ScienceCapture::decode(&data).unwrap();
    let raw = records(cap.header_bytes());
    result_code(
        ScienceCapture::decode(&with_payload(
            &data,
            &raw[..2].concat(),
            cap.selected_bytes(),
        )),
        "P_SCIENCE_ROWS",
    );
    let mut tail = cap.selected_bytes().to_vec();
    tail.extend_from_slice(b"69,1,2,3,4\n");
    result_code(
        ScienceCapture::decode(&with_payload(&data, cap.header_bytes(), &tail)),
        "P_SCIENCE_ROWS",
    );
    let mut nul = cap.selected_bytes().to_vec();
    nul[0] = 0;
    result_code(
        ScienceCapture::decode(&with_payload(&data, cap.header_bytes(), &nul)),
        "P_SCIENCE_TEXT",
    );
    nul[0] = 0xff;
    result_code(
        ScienceCapture::decode(&with_payload(&data, cap.header_bytes(), &nul)),
        "P_SCIENCE_TEXT",
    );
    result_code(
        ScienceCapture::capture(b"a,b\nc,d\ne,f", config(4, 4)),
        "P_SCIENCE_ROWS",
    );
    result_code(
        ScienceCapture::capture(
            &[raw.concat(), cap.selected_bytes().to_vec()].concat(),
            config(4, 68),
        ),
        "P_SCIENCE_ROWS",
    );
}

#[test]
fn bad_units_timezone_numbers_and_malformed_inputs_fail_closed() {
    let mut o = config(10, 68);
    o.unit = "fake unit";
    result_code(ScienceCapture::capture(WIDE, o), "P_SCIENCE_UNIT");
    o.unit = "degC";
    o.default_offset = Some("+25:00");
    result_code(ScienceCapture::capture(WIDE, o), "P_SCIENCE_OFFSET");
    o.default_offset = Some("+08:00");
    o.projection.max_gap_s = Some(f64::NAN);
    result_code(ScienceCapture::capture(WIDE, o), "P_SCIENCE_OPTIONS");
    o.projection.max_gap_s = Some(0.);
    result_code(ScienceCapture::capture(WIDE, o), "P_SCIENCE_OPTIONS");
    o.projection.max_gap_s = Some(6.);
    o.projection.accepted_range = Some((20., 10.));
    result_code(ScienceCapture::capture(WIDE, o), "P_SCIENCE_OPTIONS");
    let c = ScienceCapture::capture(WIDE, config(10, 68))
        .unwrap()
        .encode();
    result_code(
        ScienceCapture::decode(&patch(
            &c,
            "gap 4018000000000000\n",
            "gap 7ff0000000000000\n",
        )),
        "P_SCIENCE_OPTIONS",
    );
    result_code(
        ScienceCapture::decode(&patch(
            &c,
            "gap 4018000000000000\n",
            "gap 7FF0000000000000\n",
        )),
        "P_SCIENCE_FRAME",
    );
    result_code(
        ScienceCapture::capture(
            &patch(WIDE, "45,20,22,25,27", "45,20,NaN,25,27"),
            config(10, 68),
        ),
        "P_SCIENCE_DATA",
    );
    result_code(
        ScienceCapture::capture(
            &patch(WIDE, "45,20,22,25,27", "45,20,\"22,25,27"),
            config(10, 68),
        ),
        "P_SCIENCE_DATA",
    );
}

fn rectangular(rows: usize, times: usize) -> Vec<u8> {
    let mut out = String::new();
    out.push_str("label");
    for c in 0..times {
        out.push_str(&format!(",T{c}"));
    }
    out.push_str("\ndate");
    for _ in 0..times {
        out.push_str(",2026-12-15");
    }
    out.push_str("\nclock");
    for c in 0..times {
        out.push_str(&format!(",00:{:02}:{:02}Z", c / 60, c % 60));
    }
    out.push('\n');
    for r in 0..rows {
        out.push_str(&r.to_string());
        for _ in 0..times {
            out.push_str(",1");
        }
        out.push('\n');
    }
    out.into_bytes()
}

#[test]
fn exact_grid_limit_and_size_refusals() {
    let max = rectangular(64, 512);
    let c = ScienceCapture::capture(&max, config(4, 67)).unwrap();
    let (fiber, projected) = c.replay().unwrap();
    assert_eq!(fiber.channels().len(), 64);
    assert_eq!(projected.times_s.len(), 512);
    result_code(
        ScienceCapture::capture(&rectangular(65, 512), config(4, 68)),
        "P_SCIENCE_LIMIT",
    );
    result_code(
        ScienceCapture::capture(&rectangular(1, 513), config(4, 4)),
        "P_SCIENCE_LIMIT",
    );
    let mut over_input = WIDE.to_vec();
    over_input.resize(MAX_SCIENCE_CAPTURE_INPUT, 0xff);
    assert!(ScienceCapture::capture(&over_input, config(10, 68)).is_ok());
    over_input.push(0xff);
    result_code(
        ScienceCapture::capture(&over_input, config(10, 68)),
        "P_SCIENCE_LIMIT",
    );

    let mut huge = rectangular(1, 1);
    huge.pop();
    huge.resize(MAX_SCIENCE_CAPTURE_BYTES + 1, b' ');
    result_code(
        ScienceCapture::capture(&huge, config(4, 4)),
        "P_SCIENCE_LIMIT",
    );
    let c = c.encode();
    result_code(
        ScienceCapture::decode(&patch(&c, "headers ", "headers 99999999\nbad ")),
        "P_SCIENCE_FRAME",
    );
    result_code(
        ScienceCapture::decode(&vec![0; MAX_SCIENCE_CAPTURE_BYTES + 513]),
        "P_SCIENCE_LIMIT",
    );
}

#[test]
fn exact_retained_byte_cap_roundtrips_without_widening_the_scope() {
    let raw = rectangular(16, 1);
    let pieces = records(&raw);
    let mut source = pieces[0..3].concat();
    let mut padding = MAX_SCIENCE_CAPTURE_BYTES - raw.len();
    for (i, row) in pieces[3..].iter().enumerate() {
        let spaces = padding / (16 - i);
        padding -= spaces;
        source.extend_from_slice(&row[..row.len() - 1]);
        source.resize(source.len() + spaces, b' ');
        source.push(b'\n');
    }
    assert_eq!(source.len(), MAX_SCIENCE_CAPTURE_BYTES);
    assert_eq!(padding, 0);
    let frozen = ScienceCapture::capture(&source, config(4, 19)).unwrap();
    assert_eq!(
        frozen.selected_bytes(),
        &source[frozen.header_bytes().len()..]
    );
    let closed = ScienceCapture::decode(&frozen.encode()).unwrap();
    assert_eq!(closed.header_bytes(), frozen.header_bytes());
    assert_eq!(closed.selected_bytes(), frozen.selected_bytes());
    let newline = source.len() - 1;
    source[newline] = b' ';
    source.push(b'\n');
    result_code(
        ScienceCapture::capture(&source, config(4, 19)),
        "P_SCIENCE_LIMIT",
    );
}
