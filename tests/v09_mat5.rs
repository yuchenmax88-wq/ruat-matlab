use ruat::{
    Matrix, Numeric, Workspace,
    exchange::mat5::{self, Endian, Mat5},
};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

fn bytes32(order: Endian, n: u32) -> [u8; 4] {
    match order {
        Endian::Little => n.to_le_bytes(),
        Endian::Big => n.to_be_bytes(),
    }
}

fn bits64(order: Endian, n: u64) -> [u8; 8] {
    match order {
        Endian::Little => n.to_le_bytes(),
        Endian::Big => n.to_be_bytes(),
    }
}

fn external_header(order: Endian, blank: u8) -> Vec<u8> {
    let text = b"MATLAB 5.0 MAT-file, manually authored test";
    let mut out = vec![blank; 128];
    out[..text.len()].copy_from_slice(text);
    out[124..].copy_from_slice(match order {
        Endian::Little => b"\x00\x01IM",
        Endian::Big => b"\x01\x00MI",
    });
    out
}

fn regular(out: &mut Vec<u8>, order: Endian, kind: u32, body: &[u8]) {
    out.extend_from_slice(&bytes32(order, kind));
    out.extend_from_slice(&bytes32(order, body.len() as u32));
    out.extend_from_slice(body);
    out.resize(out.len().next_multiple_of(8), 0);
}

fn record(
    out: &mut Vec<u8>,
    order: Endian,
    name: &str,
    shape: &[u32],
    values: &[u64],
    small_name: bool,
) {
    let mut body = Vec::new();
    let flags: Vec<_> = [6, 0].into_iter().flat_map(|v| bytes32(order, v)).collect();
    let dims: Vec<_> = shape.iter().flat_map(|&v| bytes32(order, v)).collect();
    let data: Vec<_> = values.iter().flat_map(|&v| bits64(order, v)).collect();
    regular(&mut body, order, 6, &flags);
    regular(&mut body, order, 5, &dims);
    if small_name {
        assert!((1..=4).contains(&name.len()));
        body.extend_from_slice(&bytes32(order, (name.len() as u32) * 65536 + 1));
        body.extend_from_slice(name.as_bytes());
        body.resize(body.len().next_multiple_of(8), 0);
    } else {
        regular(&mut body, order, 1, name.as_bytes());
    }
    regular(&mut body, order, 9, &data);
    regular(out, order, 14, &body);
}

fn plain() -> Vec<u8> {
    let mut out = external_header(Endian::Little, 0);
    record(
        &mut out,
        Endian::Little,
        "Abc",
        &[1, 1],
        &[1_f64.to_bits()],
        true,
    );
    out
}

fn refusal(data: &[u8], code: &str) {
    let diagnostic = Mat5::decode(data).unwrap_err();
    assert_eq!(
        diagnostic.split_whitespace().next(),
        Some(code),
        "{diagnostic}"
    );
}

fn value_bits(matrix: &Matrix) -> Vec<u64> {
    matrix.values().iter().map(|v| v.to_bits()).collect()
}

#[test]
fn actual_bytes_decode_both_orders_with_short_names_and_real_non_square_bits() {
    let raw = [
        (-0_f64).to_bits(),
        4_f64.to_bits(),
        1,
        5_f64.to_bits(),
        3_f64.to_bits(),
        6_f64.to_bits(),
    ];
    let expected = [raw[0], raw[2], raw[4], raw[1], raw[3], raw[5]];
    for order in [Endian::Little, Endian::Big] {
        let mut file = external_header(order, if order == Endian::Big { b' ' } else { 0 });
        record(
            &mut file,
            order,
            "Z_long",
            &[1, 1],
            &[9_f64.to_bits()],
            false,
        );
        let second = file.len();
        record(&mut file, order, "Abc", &[2, 3], &raw, true);
        assert_eq!(
            &file[second + 40..second + 44],
            if order == Endian::Big {
                b"\0\x03\0\x01"
            } else {
                b"\x01\0\x03\0"
            }
        );
        let mat = Mat5::decode(&file).unwrap();
        assert_eq!(mat.source_endian, order);
        assert_eq!(mat.bytes, file.len());
        assert_eq!(mat.components, 7);
        assert_eq!(
            mat.variables
                .iter()
                .map(|v| (v.name.as_str(), v.byte_offset))
                .collect::<Vec<_>>(),
            [("Z_long", 128), ("Abc", second)]
        );
        let only = mat.import(&["Abc"]).unwrap();
        assert_eq!(only.selection.selected, ["Abc"]);
        assert_eq!(only.selection.excluded, ["Z_long"]);
        let array = only.workspace.get("Abc").unwrap();
        assert_eq!(array.dims(), (2, 3));
        assert_eq!(value_bits(array), expected);
        let text = only.workspace.encode();
        assert!(text.starts_with("ruat-workspace 1\n"));
        let reparsed = Workspace::parse(&text).unwrap();
        assert_eq!(value_bits(reparsed.get("Abc").unwrap()), expected);
        let workspace = mat.import(&[]).unwrap().workspace;
        let a = mat5::encode(&workspace, &["Z_long", "Abc"]).unwrap();
        let b = mat5::encode(&workspace, &["Abc", "Z_long"]).unwrap();
        assert_eq!(a.bytes, b.bytes);
        assert_eq!(&a.bytes[116..128], b"\0\0\0\0\0\0\0\0\0\x01IM");
        assert_eq!(&a.bytes[168..176], b"\x01\0\x03\0Abc\0");
        let round = Mat5::decode(&a.bytes).unwrap();
        assert_eq!(round.source_endian, Endian::Little);
        assert_eq!(round.variables[0].name, "Abc");
        assert_eq!(
            value_bits(round.import(&[]).unwrap().workspace.get("Abc").unwrap()),
            expected
        );
    }
}

#[test]
fn correct_header_tags_alignment_and_profile_refusals_are_distinct() {
    refusal(b"\x89HDF\r\n\x1a\n", "P_MAT5_FORMAT");
    refusal(&plain()[..100], "P_MAT5_FRAME");
    refusal(&plain()[..128], "P_MAT5_FORMAT");
    let base = plain();
    for (index, mutation, code) in [
        (44, 1, "P_MAT5_HEADER"),
        (120, 3, "P_MAT5_HEADER"),
        (125, 2, "P_MAT5_HEADER"),
        (126, b'?', "P_MAT5_HEADER"),
        (136, 0, "P_MAT5_FRAME"),
        (145, 8, "P_MAT5_STORAGE"),
        (148, 1, "P_MAT5_STORAGE"),
        (160, 0, "P_MAT5_SHAPE"),
        (171, 1, "P_MAT5_FRAME"),
        (175, 1, "P_MAT5_FRAME"),
        (176, 7, "P_MAT5_STORAGE"),
        (180, 0, "P_MAT5_FRAME"),
    ] {
        let mut corrupt = base.clone();
        corrupt[index] = mutation;
        refusal(&corrupt, code);
    }
    let mut compressed = external_header(Endian::Little, 0);
    compressed.extend_from_slice(&[15, 0, 0, 0, 1, 0, 0, 0, 42]);
    refusal(&compressed, "P_MAT5_STORAGE");
    let mut rank3 = external_header(Endian::Little, 0);
    record(&mut rank3, Endian::Little, "B", &[1, 1, 1], &[0], true);
    refusal(&rank3, "P_MAT5_SHAPE");
    let mut padded = external_header(Endian::Little, 0);
    record(&mut padded, Endian::Little, "LongN", &[1, 1], &[0], false);
    padded[181] = 42;
    refusal(&padded, "P_MAT5_FRAME");
    let mut tail = base;
    tail.push(0);
    refusal(&tail, "P_MAT5_FRAME");
}

#[test]
fn validates_late_numeric_names_and_exact_limits_before_filtering() {
    let mut a = plain();
    record(
        &mut a,
        Endian::Little,
        "Late",
        &[1, 1],
        &[f64::INFINITY.to_bits()],
        true,
    );
    refusal(&a, "P_MAT5_NONFINITE");
    let mut duplicate = plain();
    record(&mut duplicate, Endian::Little, "Abc", &[1, 1], &[42], false);
    refusal(&duplicate, "P_MAT5_NAME");
    for name in ["for", "_A", "A\0B"] {
        let mut bad = external_header(Endian::Little, 0);
        record(&mut bad, Endian::Little, name, &[1, 1], &[1], true);
        refusal(&bad, "P_MAT5_NAME");
    }
    let mut too_long = external_header(Endian::Little, 0);
    record(
        &mut too_long,
        Endian::Little,
        &"a".repeat(49),
        &[1, 1],
        &[1],
        false,
    );
    refusal(&too_long, "P_MAT5_NAME");
    let mut wide = external_header(Endian::Little, 0);
    record(&mut wide, Endian::Little, "Wide", &[100001, 1], &[], false);
    refusal(&wide, "P_MAT5_LIMIT");
    let mut two = external_header(Endian::Little, 0);
    let zeros = vec![0; 100_000];
    record(&mut two, Endian::Little, "A", &[1000, 100], &zeros, true);
    record(&mut two, Endian::Little, "B", &[100, 1000], &zeros, true);
    assert_eq!(Mat5::decode(&two).unwrap().components, 200_000);
    record(&mut two, Endian::Little, "C", &[1, 1], &[0], true);
    refusal(&two, "P_MAT5_LIMIT");
    let mut many = external_header(Endian::Little, 0);
    for i in 0..128 {
        record(
            &mut many,
            Endian::Little,
            &format!("i{i}"),
            &[1, 1],
            &[0],
            true,
        );
    }
    assert_eq!(Mat5::decode(&many).unwrap().variables.len(), 128);
    record(&mut many, Endian::Little, "Next", &[1, 1], &[0], true);
    refusal(&many, "P_MAT5_LIMIT");
}

#[test]
fn native_export_refuses_selected_complex_but_lists_excluded_and_omits_history() {
    let mut state = Workspace::default();
    state.eval("Real = 7;").unwrap();
    let scalar = |v| Matrix::new(1, 1, vec![v]).unwrap();
    state
        .insert_numeric("Complex", Numeric::complex(scalar(3.), scalar(0.)).unwrap())
        .unwrap();
    let denied = mat5::encode(&state, &[]).unwrap_err();
    assert!(denied.starts_with("P_MAT5_STORAGE "));
    let out = mat5::encode(&state, &["Real"]).unwrap();
    assert_eq!(out.history_entries_omitted, 1);
    assert_eq!(out.selection.selected, ["Real"]);
    assert_eq!(out.selection.excluded, ["Complex"]);
    let recovered = Mat5::decode(&out.bytes).unwrap().import(&[]).unwrap();
    assert!(recovered.workspace.history().is_empty());
    assert!(
        mat5::encode(&state, &["Real", "Real"])
            .unwrap_err()
            .starts_with("P_MAT5_SELECTION ")
    );
}

struct Scratch(PathBuf);

impl Scratch {
    fn create() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "ruat-mat5-p0-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn real_cli_new_only_and_whole_input_validation() {
    let dir = Scratch::create();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ruat"))
            .current_dir(&dir.0)
            .args(args)
            .output()
            .unwrap()
    };
    let input = dir.0.join("source.mat");
    let original = plain();
    fs::write(&input, &original).unwrap();
    let status = run(&["mat5", "inspect", "source.mat"]);
    assert!(status.status.success() && status.stderr.is_empty());
    assert!(
        String::from_utf8(status.stdout)
            .unwrap()
            .contains(r#""header_version":256"#)
    );
    assert!(
        run(&["mat5", "import", "source.mat", "new.ruws", "Abc"])
            .status
            .success()
    );
    let clean = fs::read(dir.0.join("new.ruws")).unwrap();
    let again = run(&["mat5", "import", "source.mat", "new.ruws"]);
    assert_eq!(again.status.code(), Some(2));
    assert!(again.stderr.is_empty());
    assert!(
        String::from_utf8(again.stdout)
            .unwrap()
            .contains("P_MAT5_DEST")
    );
    assert_eq!(fs::read(dir.0.join("new.ruws")).unwrap(), clean);
    assert!(
        run(&["mat5", "export", "new.ruws", "canonical.mat"])
            .status
            .success()
    );
    assert!(
        run(&["mat5", "import", "canonical.mat", "fresh.ruws"])
            .status
            .success()
    );
    assert_eq!(fs::read(dir.0.join("fresh.ruws")).unwrap(), clean);
    assert_eq!(fs::read(&input).unwrap(), original);
    let mut invalid = original;
    record(
        &mut invalid,
        Endian::Little,
        "LateBad",
        &[1, 1],
        &[f64::NAN.to_bits()],
        false,
    );
    fs::write(dir.0.join("invalid.mat"), invalid).unwrap();
    let refusal = run(&["mat5", "import", "invalid.mat", "refused.ruws", "Abc"]);
    assert_eq!(refusal.status.code(), Some(2));
    assert!(
        String::from_utf8(refusal.stdout)
            .unwrap()
            .contains("P_MAT5_NONFINITE")
    );
    assert!(!dir.0.join("refused.ruws").exists());
}
