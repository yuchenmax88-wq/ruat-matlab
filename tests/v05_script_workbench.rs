use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU32, Ordering},
};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn folder() -> PathBuf {
    loop {
        let candidate = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "ruat-v05-script-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => return candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("unable to create isolated test directory: {e}"),
        }
    }
}

fn driver(command: &[&str], text: &[u8], destination: Option<&Path>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ruat"));
    c.args(command);
    if let Some(path) = destination {
        c.arg(path);
    }
    let mut p = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(text).unwrap();
    p.wait_with_output().unwrap()
}

fn run(text: &[u8]) -> Output {
    driver(&["workbench", "session-script-run"], text, None)
}

fn save(text: &[u8], path: &Path) -> Output {
    driver(&["workbench", "session-script-save"], text, Some(path))
}

fn computed(out: Output) -> Vec<u8> {
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stderr.is_empty());
    assert!(String::from_utf8_lossy(&out.stdout).contains(r#""status":"computed""#));
    out.stdout
}

fn refused(out: Output, part: &str) {
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let result = String::from_utf8(out.stdout).unwrap();
    assert!(result.contains(r#""status":"error""#), "{result}");
    assert!(result.contains(part), "{result}");
    assert!(!result.contains(r#""status":"computed""#), "{result}");
}

#[test]
fn raw_native_matches_old_calc_for_real_and_complex_and_never_resumes() {
    let root = folder();
    let file = root.join("输入.m");
    let text = "\u{feff}% 参数𠮷\r\nA=[1 2;3 4];\r\nB=A*[1;2];\r\nH=complex(B,-B);\r\n";
    fs::write(&file, text.as_bytes()).unwrap();
    let actual = computed(run(text.as_bytes()));
    assert_eq!(actual, computed(driver(&["calc"], b"", Some(&file))));
    let content = String::from_utf8_lossy(&actual);
    assert!(content.contains(r#""data":[5,11]"#), "{content}");
    assert!(content.contains(r#""imag":[-5,-11]"#), "{content}");
    refused(run(b"x=B;"), "line 1");
    refused(run(b"x=1;\nmissing(1);"), "line 2");
    assert_eq!(computed(run(text.as_bytes())), actual);
}

#[test]
fn byte_bound_nul_arity_and_output_budget_fail_closed() {
    let mut maximum = vec![b'%'; 128 * 1024];
    maximum[..6].copy_from_slice(b"x=1;\n%");
    assert!(String::from_utf8_lossy(&computed(run(&maximum))).contains(r#""data":[1]"#));
    refused(run(&[maximum, vec![b' ']].concat()), "byte limit");
    refused(run(b"% comment\0\nx=1;"), "NUL");
    refused(run(b"\xffx=1;"), "UTF-8");
    refused(
        driver(
            &["workbench", "session-script-run", "unexpected"],
            b"",
            None,
        ),
        "standalone RUAT script",
    );
    computed(run(b"x=ones(1,4096);"));
    refused(run(b"x=ones(1,4097);"), "display budget");
    refused(run(b"x=ones(1,1024)*1e308;"), "256 KiB");
}

#[test]
fn draft_save_preserves_raw_m_syntax_and_refuses_overwrite() {
    let root = folder();
    let saved = root.join("草稿.M");
    let invalid = "\u{feff}% 还未有效\r\nA=[1,2\r\n";
    let result = save(invalid.as_bytes(), &saved);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("script_saved"));
    assert_eq!(fs::read(&saved).unwrap(), invalid.as_bytes());
    refused(run(invalid.as_bytes()), "line 2");
    refused(save(b"changed", &saved), "safe save refused");
    assert_eq!(fs::read(&saved).unwrap(), invalid.as_bytes());
    refused(save(b"no extension", &root.join("bad.ruaw")), "new .m path");
    refused(save(b"syntax\0", &root.join("bad.m")), "NUL");
    assert!(!root.join("bad.m").exists());
    assert!(!root.join("bad.ruaw").exists());
}
