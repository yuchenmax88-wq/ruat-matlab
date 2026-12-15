//! CLI acceptance draft. Run only after applying the separately reviewed
//! route and module wiring. All paths/data below are synthetic and owned by
//! this test. No GUI, MATLAB, network, or saved user data is needed.
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const RUAT: &str = env!("CARGO_BIN_EXE_ruat");
const WIDE: &[u8] = include_bytes!("v06_legacy_native_wide.csv");
static UNIQUE: AtomicUsize = AtomicUsize::new(0);

fn scratch() -> PathBuf {
    let ticket = UNIQUE.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "ruat-science-project-cli-{}-{ticket}",
        std::process::id()
    ));
    fs::create_dir(&root).expect("require a fresh explicitly owned synthetic directory");
    root
}

fn action(
    dir: &Path,
    action: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    input: Option<&[u8]>,
) -> Output {
    let mut cmd = Command::new(RUAT);
    // A fresh process for each invocation; never reuse app or working dir.
    cmd.current_dir(dir).arg("workbench").arg(action).args(args);
    let Some(input) = input else {
        return cmd.output().expect("run CLI");
    };
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn CLI");
    // Rejections may terminate before draining stdin; observe that outcome,
    // not a Windows early-EOF transport race. Cases use only small fixtures.
    match child.stdin.take().unwrap().write_all(input) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(err) => panic!("test transport failed: {err}"),
    }
    child.wait_with_output().expect("CLI result")
}

fn good(out: Output) -> Vec<u8> {
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn refusal(out: Output) -> String {
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Like existing workbench commands, main emits one structured diagnosis
    // on stdout. There must be no success frame, partial capture or preview.
    let raw = std::str::from_utf8(&out.stdout).unwrap();
    let mut lines = raw.lines();
    let line = lines.next().unwrap_or("");
    let detail = line
        .strip_prefix(r#"{"schema":1,"status":"error","message":""#)
        .and_then(|s| s.strip_suffix("\"}"))
        .filter(|s| !s.is_empty());
    assert!(
        detail.is_some() && lines.next().is_none(),
        "unexpected refusal packet: {raw}"
    );
    detail.unwrap().to_owned()
}

fn stage_args(csv: &Path) -> Vec<OsString> {
    let mut a = vec![csv.as_os_str().to_owned()];
    a.extend(
        [
            "10",
            "68",
            "+08:00",
            "degC",
            "--include-original-selection",
            "--gap",
            "6",
            "--range",
            "0",
            "100",
        ]
        .into_iter()
        .map(OsString::from),
    );
    a
}

fn model() -> Vec<u8> {
    let view = "{\"opaque\":\"C:/sensitive-literal-do-not-interpret\"}\r\n";
    let source = "# 原始模型\r\nruat-graph 1\r\ntime 0.25 0.75\r\nblock y scope V\r\nblock u constant V 2\r\nwire u y\r\n";
    format!(
        "ruat-workbench 1\nview {:07}\n{view}\nmodel {:07}\n{source}\nend\n",
        view.len(),
        source.len()
    )
    .into_bytes()
}

fn packet(bytes: &[u8]) -> (&[u8], &[u8]) {
    let sep = bytes
        .windows(2)
        .position(|x| x == b"\n\n")
        .expect("packet separator");
    let header = std::str::from_utf8(&bytes[..sep]).unwrap();
    let mut lines = header.lines();
    assert_eq!(lines.next(), Some("ruat-science-stage 1"));
    let parse = |line: Option<&str>, key: &str| -> usize {
        line.and_then(|s| s.strip_prefix(key))
            .expect("packet lengths")
            .parse()
            .unwrap()
    };
    let a = parse(lines.next(), "project ");
    let b = parse(lines.next(), "preview ");
    assert!(lines.next().is_none());
    let content = &bytes[sep + 2..];
    assert_eq!(content.len(), a + b, "no discarded trailing bytes");
    content.split_at(a)
}

#[test]
fn stages_once_matches_legacy_then_saves_same_project_and_reopens_after_a_move() {
    let dir = scratch();
    let other = dir.join("unrelated destination 工程");
    fs::create_dir(&other).unwrap();
    let csv = dir.join("selected data 光纤.csv");
    let old = dir.join("exact old engineering.ruaw");
    fs::write(&csv, WIDE).unwrap();
    let original_model = model();
    fs::write(&old, &original_model).unwrap();
    let expected = good(action(
        &dir,
        "science-legacy",
        [
            csv.as_os_str(),
            OsStr::new("10"),
            OsStr::new("68"),
            OsStr::new("+08:00"),
            OsStr::new("degC"),
            OsStr::new("--gap"),
            OsStr::new("6"),
            OsStr::new("--range"),
            OsStr::new("0"),
            OsStr::new("100"),
        ],
        None,
    ));
    let mut args = stage_args(&csv);
    args.extend(["--engineering".into(), old.as_os_str().to_owned()]);
    let complete = good(action(&dir, "science-project-stage", &args, None));
    let (frozen, view) = packet(&complete);
    assert_eq!(view, expected);
    assert!(frozen.starts_with(b"ruat-science-project 1\n"));
    assert!(
        frozen.ends_with(&original_model),
        "entire inner v1 bytes are retained"
    );
    assert!(
        !frozen
            .windows(b"excluded-row".len())
            .any(|b| b == b"excluded-row")
    );
    assert!(
        !String::from_utf8_lossy(frozen).contains("selected data"),
        "no path/basename saved"
    );
    for token in [
        r#""first_row":10"#,
        r#""last_row":68"#,
        r#""offset":"Z""#,
        r#"["linear",null,"4040000000000000""#,
        r#"["missing",null,null,null,null]"#,
    ] {
        assert!(String::from_utf8_lossy(view).contains(token), "{token}");
    }

    // Prove there are no lazy reads of either original source during save,
    // reopen, or in-memory preview. All moves affect only synthetic files.
    fs::rename(&csv, dir.join("gone.csv")).unwrap();
    fs::write(&csv, b"replacement NOT a valid legacy CSV").unwrap();
    fs::rename(&old, dir.join("gone.ruaw")).unwrap();
    fs::write(&old, b"replacement NOT a valid model").unwrap();
    let saved = dir.join("frozen.rusp");
    let save_args = [
        saved.as_os_str(),
        OsStr::new("--confirm-original-selection"),
    ];
    good(action(
        &dir,
        "science-project-save",
        save_args,
        Some(frozen),
    ));
    assert_eq!(fs::read(&saved).unwrap(), frozen);
    assert!(
        refusal(action(
            &dir,
            "science-project-save",
            save_args,
            Some(frozen),
        ))
        .contains("destination already exists")
    );
    assert_eq!(fs::read(&saved).unwrap(), frozen);
    let moved = other.join("portable.rusp");
    fs::rename(&saved, &moved).unwrap();
    let reopened = good(action(&other, "science-project-open", [&moved], None));
    let (again, replot) = packet(&reopened);
    assert_eq!(again, frozen);
    assert_eq!(replot, expected);
    assert_eq!(
        good(action(
            &other,
            "science-project-preview",
            [] as [&str; 0],
            Some(again)
        )),
        expected
    );
}

#[test]
fn rejects_wrong_scope_option_order_unknown_formats_and_partial_outputs() {
    let root = scratch();
    let csv = root.join("synthetic.csv");
    fs::write(&csv, WIDE).unwrap();
    let args = stage_args(&csv);
    let staged = good(action(&root, "science-project-stage", &args, None));
    let (capture, _) = packet(&staged);
    assert!(
        std::str::from_utf8(capture)
            .unwrap()
            .contains("\nengineering 0\n")
    );
    let mut no_confirm = args.clone();
    no_confirm.remove(5);
    assert!(
        refusal(action(&root, "science-project-stage", &no_confirm, None))
            .contains("--include-original-selection")
    );
    let mut wrong_order = args[..6].to_vec();
    wrong_order.extend(
        ["--range", "0", "100", "--gap", "6"]
            .into_iter()
            .map(OsString::from),
    );
    assert!(
        refusal(action(&root, "science-project-stage", &wrong_order, None))
            .contains("--include-original-selection")
    );
    let mut underflow = args.clone();
    underflow[8..].clone_from_slice(&["--range".into(), "1e-999".into(), "100".into()]);
    assert!(
        refusal(action(&root, "science-project-stage", &underflow, None))
            .contains("nonzero decimal underflows")
    );
    let unknown_model = root.join("wrong.ruaw");
    fs::write(&unknown_model, b"ruat-workbench 2\nend\n").unwrap();
    let mut invalid = args;
    invalid.extend(["--engineering".into(), unknown_model.into_os_string()]);
    assert!(
        refusal(action(&root, "science-project-stage", &invalid, None))
            .contains("P_SCIENCE_PROJECT_ENGINEERING")
    );

    let bad = root.join("bad.rusp");
    let other_format = root.join("bad.ruaw");
    let save = |target: &Path, b: &[u8]| {
        action(
            &root,
            "science-project-save",
            [
                target.as_os_str(),
                OsStr::new("--confirm-original-selection"),
            ],
            Some(b),
        )
    };
    let mut trailing = capture.to_vec();
    trailing.push(0);
    for data in [
        b"ruat-science-project 2\n".as_slice(),
        &trailing,
        &staged,
        &capture[..capture.len() - 1],
    ] {
        refusal(save(&bad, data));
        assert!(!bad.exists(), "never publish a partial archive");
        refusal(action(
            &root,
            "science-project-preview",
            [] as [&str; 0],
            Some(data),
        ));
    }
    assert!(refusal(save(&other_format, capture)).contains("explicit absolute .rusp path"));
    refusal(action(&root, "science-project-save", [&bad], Some(capture)));
    assert!(!bad.exists() && !other_format.exists());
    fs::write(&bad, &trailing).unwrap();
    refusal(action(&root, "science-project-open", [&bad], None));
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        3,
        "no incidental or staging output"
    );
}

#[test]
fn same_destination_race_publishes_only_one_complete_candidate() {
    let root = scratch();
    let csv = root.join("source.csv");
    fs::write(&csv, WIDE).unwrap();
    let mut mutated = WIDE.to_vec();
    let at = mutated
        .windows(b"45,20,22,25,27".len())
        .position(|s| s == b"45,20,22,25,27")
        .unwrap();
    mutated[at + 4] = b'1';
    let a = good(action(
        &root,
        "science-project-stage",
        stage_args(&csv),
        None,
    ));
    fs::write(&csv, &mutated).unwrap();
    let b = good(action(
        &root,
        "science-project-stage",
        stage_args(&csv),
        None,
    ));
    let (left, _) = packet(&a);
    let (right, _) = packet(&b);
    assert_ne!(left, right);
    let dest = root.join("race.rusp");
    let one = |data: &[u8]| {
        action(
            &root,
            "science-project-save",
            [dest.as_os_str(), OsStr::new("--confirm-original-selection")],
            Some(data),
        )
    };
    let results = std::thread::scope(|scope| {
        let first = scope.spawn(|| one(left));
        let next = scope.spawn(|| one(right));
        [first.join().unwrap(), next.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|r| r.status.success()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| r.status.code() == Some(2))
            .count(),
        1
    );
    assert_eq!(
        fs::read(&dest).unwrap(),
        if results[0].status.success() {
            left
        } else {
            right
        }
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}
