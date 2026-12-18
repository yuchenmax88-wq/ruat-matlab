use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
const COMMAND: &str = "prj-inspect-definition";
const DECLARATION: &str = r#"<?xml version='1.0' encoding='UTF-8'?>"#;
const MARKER: &str = r#"<MATLABProject xmlns="http://www.mathworks.com/MATLABProjectFile"/>"#;
const PRIVATE_NAME: &str = "/redact/name/投影";
const PRIVATE_TARGET: &str = "private-action-08.m";
const NO_SUCH_FILE: &str = "opaque-missing-member.txt";

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let ticks = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("ruat-prj-{}-{ticks}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn create(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort_unstable();
        names
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn command(dir: &Temp, args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ruat"))
        .current_dir(&dir.0)
        .args(args)
        .output()
        .unwrap()
}

fn invoke(dir: &Temp, input: &Path) -> Output {
    command(dir, &[OsStr::new(COMMAND), input.as_os_str()])
}

fn text(o: Output, code: i32) -> String {
    assert_eq!(o.status.code(), Some(code), "{o:?}");
    assert!(o.stderr.is_empty(), "unexpected stderr");
    String::from_utf8(o.stdout).unwrap()
}

fn error(o: Output, expected_code: &str, at: Option<usize>) {
    let offset = at.map_or_else(|| "null".into(), |n| n.to_string());
    assert_eq!(
        text(o, 2).trim_end_matches("\r\n").trim_end_matches('\n'),
        format!(
            r#"{{"schema":1,"status":"error","message":"{expected_code}","diagnostic":{{"code":"{expected_code}","byte_offset":{offset}}}}}"#
        )
    );
}

fn doc(body: &str) -> String {
    format!(
        "{DECLARATION}<project MetadataType='monolithic'><Info Location='ProjectData'><Info Name='{PRIVATE_NAME}'/></Info>{body}</project>"
    )
}

#[test]
fn explicit_monolithic_operand_reports_only_metadata_and_no_paths() {
    let dir = Temp::new();
    let data = doc(&format!(
        concat!(
            "<Files Location='Root'><File Location='{0}'/></Files>",
            "<EntryPoints Location='Root'><EntryPoint><Info File='{1}' Type='StartUp'/></EntryPoint></EntryPoints>",
            "<References Location='Root'><Reference><Info Ref='../private-neighbor.prj'/></Reference></References>"
        ),
        NO_SUCH_FILE, PRIVATE_TARGET
    ));
    let input = dir.create("chosen.xml", &data);
    let marker = format!("{DECLARATION}{MARKER}");
    let _launcher = dir.create("adjacent.prj", marker.as_bytes());
    let before = dir.files();
    let at = data.find(PRIVATE_NAME).unwrap();
    let expected = format!(
        concat!(
            r#"{{"schema":"ruat-prj-definition-inspect/1","operation":"inspect","status":"inspect_only","#,
            r#""profile":"observed-monolithic-xml","bytes":{},"elements":11,"max_depth":4,"#,
            r#""project_name_present":true,"project_name_span":[{},{}],"#,
            r#""members":{{"declarations":1,"marked_directories":0,"nested":0}},"#,
            r#""entries":{{"basic":0,"startup":1,"shutdown":0}},"#,
            r#""references":{{"project_paths":0,"project_references":1,"working_folders":0,"#,
            r#""lexical_no_parent_escape":0,"lexical_outside_root_or_external_looking":1,"unclassified":0}},"#,
            r#""member_existence_checked":false,"references_followed":false,"executed":false,"wrote_output":false}}"#
        ),
        data.len(),
        at,
        at + PRIVATE_NAME.len(),
    );
    let got = text(invoke(&dir, &input), 0);
    assert!(got.ends_with('\n'));
    assert_eq!(got.trim_end(), expected);
    assert_eq!(dir.files(), before);
    assert_eq!(fs::read(&input).unwrap(), data.as_bytes());
    assert_eq!(
        fs::read(dir.0.join("adjacent.prj")).unwrap(),
        marker.as_bytes()
    );
    for hidden in [
        PRIVATE_NAME,
        PRIVATE_TARGET,
        NO_SUCH_FILE,
        "private-neighbor.prj",
        "chosen.xml",
    ] {
        assert!(!got.contains(hidden), "disclosed {hidden}");
    }
}

#[test]
fn refusals_never_fall_back_to_adjacent_definition() {
    let dir = Temp::new();
    let known = doc("");
    dir.create("Project.xml", &known);
    let marker = format!("{DECLARATION}{MARKER}");
    let launcher = dir.create("other.prj", &marker);
    error(invoke(&dir, &launcher), "P_PRJ_USAGE", None);
    let input = dir.create("marker.xml", &marker);
    error(
        invoke(&dir, &input),
        "P_PRJ_NAMESPACE",
        Some(marker.find("xmlns").unwrap()),
    );
    let linked = format!("{DECLARATION}<project MetadataType='linked'/>");
    let input = dir.create("linked.xml", &linked);
    error(
        invoke(&dir, &input),
        "P_PRJ_NOT_MONOLITHIC",
        Some(linked.find("linked").unwrap()),
    );
    let unknown = doc("<Mystery/>");
    let input = dir.create("unknown.xml", &unknown);
    error(
        invoke(&dir, &input),
        "P_PRJ_UNKNOWN_ELEMENT",
        Some(unknown.find("Mystery").unwrap()),
    );
    let other = format!("{DECLARATION}<Unknown/>");
    let input = dir.create("other.xml", &other);
    error(
        invoke(&dir, &input),
        "P_PRJ_NOT_MONOLITHIC",
        Some(other.find("Unknown").unwrap()),
    );
    error(
        invoke(&dir, &dir.0.join("absent.xml")),
        "P_PRJ_SOURCE_IO",
        None,
    );
    let input = dir.0.join("not-a-file.xml");
    fs::create_dir(&input).unwrap();
    error(invoke(&dir, &input), "P_PRJ_SOURCE_KIND", None);
    let input = dir.create("oversize.xml", [0xff_u8; 8193]);
    error(invoke(&dir, &input), "P_PRJ_INPUT_LIMIT", Some(8192));
    let input = dir.0.join("Project.xml");
    let output = dir.0.join("never-created");
    let before = dir.files();
    error(
        command(
            &dir,
            &[OsStr::new(COMMAND), input.as_os_str(), output.as_os_str()],
        ),
        "P_PRJ_USAGE",
        None,
    );
    assert_eq!(dir.files(), before);
    assert_eq!(fs::read(&input).unwrap(), known.as_bytes());
}

#[test]
fn help_limits_the_dialect_and_arguments() {
    let dir = Temp::new();
    let got = text(command(&dir, &[OsStr::new("--help")]), 0);
    assert!(got.lines().any(|line| line ==
        "ruat prj-inspect-definition PROJECT.xml  (monolithic MATLAB project metadata only; no launcher/linked descriptors)"));
    error(command(&dir, &[OsStr::new(COMMAND)]), "P_PRJ_USAGE", None);
    assert!(dir.files().is_empty());
}

#[cfg(unix)]
#[test]
fn explicit_symlink_operand_refuses() {
    let dir = Temp::new();
    let input = dir.create("regular.xml", doc(""));
    let alias = dir.0.join("linked.xml");
    std::os::unix::fs::symlink(&input, &alias).unwrap();
    error(invoke(&dir, &alias), "P_PRJ_SOURCE_KIND", None);
}
