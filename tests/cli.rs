use std::{fs, path::Path, process::Command};
#[test]
fn verify_protocol_and_refuse_overwrite() {
    let dir = std::env::temp_dir().join(format!(
        "ruat-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let project = dir.join("test.ruat");
    let rc = include_str!("../projects/rc.ruat");
    let call = |text: &str, store: bool, code: i32, status: &str| {
        fs::write(&project, text).unwrap();
        let mut c = Command::new(env!("CARGO_BIN_EXE_ruat"));
        c.arg("run")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("data/catalog.tsv"))
            .arg(&project);
        if store {
            c.arg(dir.join("new"));
        }
        let response = c.output().unwrap();
        assert_eq!(response.status.code(), Some(code));
        let json = String::from_utf8(response.stdout).unwrap();
        assert!(json.contains(&format!("\"status\":\"{status}\"")), "{json}");
    };
    call(rc, true, 0, "pass");
    let path = dir.join("new/result.json");
    let first = fs::read(&path).unwrap();
    call(rc, true, 2, "error");
    assert_eq!(first, fs::read(&path).unwrap());
    call(&rc.replace("3.1606027941427883", "0"), false, 1, "fail");
    call(rc.split("check").next().unwrap(), false, 3, "unchecked");
    call("unknown format", false, 2, "error");
    fs::remove_dir_all(dir).unwrap();
}
