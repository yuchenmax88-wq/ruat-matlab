use ruat::{
    Matrix, Numeric, Workspace,
    exchange::mat4::{self, Endian, Mat4},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

fn fixture(
    endian: Endian,
    name: &str,
    rows: i32,
    cols: i32,
    re: &[u64],
    im: Option<&[u64]>,
) -> Vec<u8> {
    let mut data = Vec::new();
    let mopt = if endian == Endian::Big { 1000 } else { 0 };
    for v in [
        mopt,
        rows,
        cols,
        i32::from(im.is_some()),
        i32::try_from(name.len() + 1).unwrap(),
    ] {
        data.extend(match endian {
            Endian::Little => v.to_le_bytes(),
            Endian::Big => v.to_be_bytes(),
        });
    }
    data.extend_from_slice(name.as_bytes());
    data.push(0);
    for &value in re.iter().chain(im.into_iter().flatten()) {
        data.extend(match endian {
            Endian::Little => value.to_le_bytes(),
            Endian::Big => value.to_be_bytes(),
        });
    }
    data
}

fn word(x: f64) -> u64 {
    x.to_bits()
}

fn bit_values(matrix: &Matrix) -> Vec<u64> {
    matrix.values().iter().map(|v| v.to_bits()).collect()
}

#[test]
fn non_square_planes_and_all_zero_complex_bits_are_exact_in_both_endians() {
    let logical = [word(1.), word(-0.), 1, word(9.), word(4.), word(2.)];
    let column = [
        logical[0], logical[3], logical[1], logical[4], logical[2], logical[5],
    ];
    let im_column = [word(-0.), 0, 0, 0, 0, word(-0.)];
    for endian in [Endian::Little, Endian::Big] {
        let mat = fixture(endian, "End", 2, 3, &column, Some(&im_column));
        let contents = Mat4::decode(&mat).unwrap();
        assert_eq!(contents.source_endian, endian);
        assert_eq!(contents.components, 12);
        assert_eq!(contents.variables[0].kind(), "complex");
        let ws = contents.import(&[]).unwrap().workspace;
        let shape = ws.numeric("End").unwrap();
        assert_eq!(shape.dims(), (2, 3));
        assert_eq!(bit_values(shape.real()), logical);
        assert_eq!(
            bit_values(shape.imaginary().unwrap()),
            [word(-0.), 0, 0, 0, 0, word(-0.)]
        );
        let native = Workspace::parse(&ws.encode()).unwrap();
        let output = mat4::encode(&native, &[]).unwrap();
        assert_eq!(
            output.bytes,
            fixture(Endian::Little, "End", 2, 3, &column, Some(&im_column))
        );
    }
}

#[test]
fn whole_file_scope_rejects_late_storage_and_nonfinite() {
    let good = fixture(Endian::Little, "OK", 1, 1, &[word(1.)], None);
    let mixed = fixture(Endian::Big, "Other", 1, 1, &[word(1.)], None);
    let bad = fixture(
        Endian::Little,
        "Later",
        1,
        1,
        &[word(1.)],
        Some(&[word(f64::INFINITY)]),
    );
    let mut f32_header = good.clone();
    f32_header[0] = 10;
    for (candidate, code) in [
        (f32_header, "P_MAT4_STORAGE"),
        ([good.clone(), mixed].concat(), "P_MAT4_STORAGE"),
        ([good.clone(), bad].concat(), "P_MAT4_NONFINITE"),
        ([good.clone(), good.clone()].concat(), "P_MAT4_NAME"),
        ([good, vec![0]].concat(), "P_MAT4_FRAME"),
    ] {
        assert!(Mat4::decode(&candidate).unwrap_err().starts_with(code));
    }
    assert!(
        Mat4::decode(&fixture(Endian::Little, "end", 1, 1, &[0], None))
            .unwrap_err()
            .starts_with("P_MAT4_NAME")
    );
    assert!(
        Mat4::decode(b"MATLAB 5.0 MAT-file")
            .unwrap_err()
            .starts_with("P_MAT4_FORMAT")
    );
}

#[test]
fn selected_native_export_reports_omissions_and_never_evaluates_history() {
    let mut ws = Workspace::parse("ruat-workspace 1\nvar\tThisNameIsTooLongForMat4\t1\t1\t9\nvar\tB\t1\t1\t2\nhistory\tTHIS MUST NOT RUN\n").unwrap();
    let hidden = Numeric::complex(
        Matrix::new(1, 1, vec![-0.]).unwrap(),
        Matrix::new(1, 1, vec![0.]).unwrap(),
    )
    .unwrap();
    ws.insert_numeric("A", hidden).unwrap();
    assert!(
        mat4::encode(&ws, &[])
            .unwrap_err()
            .starts_with("P_MAT4_NAME")
    );
    let a = mat4::encode(&ws, &["B", "A"]).unwrap();
    let b = mat4::encode(&ws, &["A", "B"]).unwrap();
    assert_eq!(a.bytes, b.bytes);
    assert_eq!(a.history_entries_omitted, 1);
    assert_eq!(a.selection.selected, ["A", "B"]);
    assert_eq!(a.selection.excluded, ["ThisNameIsTooLongForMat4"]);
    assert!(
        mat4::encode(&ws, &["A", "A"])
            .unwrap_err()
            .starts_with("P_MAT4_SELECTION")
    );
    let imported = Mat4::decode(&a.bytes).unwrap().import(&["A"]).unwrap();
    assert!(imported.workspace.history().is_empty());
    assert_eq!(imported.selection.excluded, ["B"]);
}

#[test]
fn declared_sizes_and_aggregate_limits_refuse_before_missing_payload() {
    let too_wide = fixture(Endian::Little, "Huge", 1, 100_001, &[], None);
    assert!(
        Mat4::decode(&too_wide)
            .unwrap_err()
            .starts_with("P_MAT4_LIMIT")
    );
    let n = 100_000;
    let full = vec![0_u64; n];
    let mut maximum = fixture(Endian::Little, "Max", 1, 100_000, &full, Some(&full));
    assert_eq!(Mat4::decode(&maximum).unwrap().components, 200_000);
    maximum.extend(fixture(Endian::Little, "Extra", 1, 1, &[], None));
    assert!(
        Mat4::decode(&maximum)
            .unwrap_err()
            .starts_with("P_MAT4_LIMIT")
    );
    let mut many = Vec::new();
    for i in 0..128 {
        many.extend(fixture(
            Endian::Little,
            &format!("name{i}"),
            1,
            1,
            &[0],
            None,
        ));
    }
    assert_eq!(Mat4::decode(&many).unwrap().variables.len(), 128);
    many.extend(fixture(Endian::Little, "extra", 1, 1, &[0], None));
    assert!(Mat4::decode(&many).unwrap_err().starts_with("P_MAT4_LIMIT"));
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..32 {
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("ruat-v09-mat4-{}-{seq}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => panic!("could not create test directory: {e}"),
            }
        }
        panic!("could not reserve test directory");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cli(cwd: &Path, args: &[&str], exit: i32) -> Output {
    let answer = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        answer.status.code(),
        Some(exit),
        "{args:?}: {}",
        String::from_utf8_lossy(&answer.stdout)
    );
    assert!(answer.stderr.is_empty());
    answer
}

#[test]
fn real_cli_import_resume_scatter_export_and_fresh_reimport() {
    let s = Scratch::new();
    let p = s.0.as_path();
    let t = [word(3.), word(1.), word(2.)];
    let y = [word(5.), word(8.), word(-2.)];
    let z = fixture(Endian::Big, "Z", 1, 1, &[word(-0.)], Some(&[1]));
    let bytes = [
        fixture(Endian::Big, "y", 3, 1, &y, None),
        z,
        fixture(Endian::Big, "t", 3, 1, &t, None),
    ]
    .concat();
    fs::write(p.join("input.mat"), &bytes).unwrap();
    cli(p, &["mat4", "import", "input.mat", "imported.ruws"], 0);
    fs::write(
        p.join("math.m"),
        "scaled=2*y;\nplotdata=t*[1 0]+scaled*[0 1];\n",
    )
    .unwrap();
    cli(p, &["resume", "imported.ruws", "math.m", "math"], 0);
    let plotting = fs::read_dir(p.join("math"))
        .unwrap()
        .find_map(|item| {
            let name = item.unwrap().file_name().into_string().unwrap();
            name.ends_with("_plotdata.csv").then_some(name)
        })
        .unwrap();
    let plot_file = std::path::absolute(p.join("math").join(&plotting)).unwrap();
    assert!(plot_file.is_absolute());
    assert_eq!(
        fs::read_to_string(&plot_file).unwrap(),
        "3,10\n1,16\n2,-4\n"
    );
    let scatter = cli(
        p,
        &[
            "scatter",
            plot_file.to_str().unwrap(),
            "comma",
            "no-header",
            "1",
            "2",
            "1",
            "1",
        ],
        0,
    );
    let report = String::from_utf8(scatter.stdout).unwrap();
    assert!(report.contains(r#""complete_pairs":3,"sampled":false"#));
    cli(
        p,
        &[
            "mat4",
            "export",
            "math/workspace.ruws",
            "selected.mat",
            "t",
            "Z",
            "scaled",
        ],
        0,
    );
    let wire = fs::read(p.join("selected.mat")).unwrap();
    assert_eq!(Mat4::decode(&wire).unwrap().source_endian, Endian::Little);
    cli(p, &["mat4", "import", "selected.mat", "fresh.ruws"], 0);
    let fresh = Workspace::parse(&fs::read_to_string(p.join("fresh.ruws")).unwrap()).unwrap();
    assert_eq!(
        fresh
            .variables()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["Z", "scaled", "t"]
    );
    assert_eq!(
        bit_values(fresh.get("scaled").unwrap()),
        [word(10.), word(16.), word(-4.)]
    );
    assert_eq!(bit_values(fresh.numeric("Z").unwrap().real()), [word(-0.)]);
    assert_eq!(
        bit_values(fresh.numeric("Z").unwrap().imaginary().unwrap()),
        [1]
    );
    assert!(fresh.history().is_empty());
    assert_eq!(fs::read(p.join("input.mat")).unwrap(), bytes);
}

#[test]
fn failed_parse_selection_and_publication_do_not_write_or_replace_files() {
    let s = Scratch::new();
    let p = s.0.as_path();
    let first = fixture(Endian::Little, "Keep", 1, 1, &[word(42.)], None);
    let later = fixture(Endian::Little, "Late", 1, 1, &[word(f64::NAN)], None);
    fs::write(p.join("good.mat"), &first).unwrap();
    fs::write(
        p.join("late.mat"),
        [first.as_slice(), later.as_slice()].concat(),
    )
    .unwrap();
    fs::write(p.join("existing.ruws"), "keep\n").unwrap();
    let sentinel = p.join(".ruat-stage-sentinel.tmp");
    fs::write(&sentinel, "not this invocation\n").unwrap();
    for (args, code) in [
        (
            &["mat4", "import", "late.mat", "existing.ruws", "Keep"][..],
            "P_MAT4_NONFINITE",
        ),
        (
            &["mat4", "import", "good.mat", "fresh.ruws", "Missing"][..],
            "P_MAT4_SELECTION",
        ),
        (
            &["mat4", "import", "good.mat", "existing.ruws"][..],
            "P_MAT4_DEST",
        ),
        (&["mat4", "inspect", "good.mat", "Keep"][..], "P_MAT4_USAGE"),
    ] {
        let z = cli(p, args, 2);
        assert!(String::from_utf8(z.stdout).unwrap().contains(code));
    }
    let files = fs::read_dir(p)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        files,
        [
            ".ruat-stage-sentinel.tmp",
            "existing.ruws",
            "good.mat",
            "late.mat"
        ]
        .map(str::to_owned)
        .into_iter()
        .collect()
    );
    assert_eq!(
        fs::read_to_string(p.join("existing.ruws")).unwrap(),
        "keep\n"
    );
    assert_eq!(
        fs::read_to_string(sentinel).unwrap(),
        "not this invocation\n"
    );
}
