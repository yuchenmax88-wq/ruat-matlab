use ruat::{
    engineering_project::{Asset, CanvasCheck, EngineeringProject},
    exchange::mdl::Mdl,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const PRIMARY: &str = r#"Model {
  Name "PeriodicMdl"
  Version 7.8
  SavedCharacterEncoding "UTF-8"
  Array {
    Type "Handle"
    Dimension 1
    Simulink.ConfigSet {
      $ObjectID 1
      Version "1.11.1"
      Array {
        Type "Handle"
        Dimension 1
        Simulink.SolverCC {
          $ObjectID 2
          Version "1.11.1"
          Components []
          StartTime "0.0"
          StopTime "0.75"
          FixedStep "0.25"
          SolverMode "SingleTasking"
          ConcurrentTasks off
          SolverName "FixedStepDiscrete"
          Solver "FixedStepDiscrete"
        }
        PropName "Components"
      }
      Name "Configuration"
    }
    PropName "ConfigurationSets"
  }
  Simulink.ConfigSet {
    $PropName "ActiveConfigurationSet"
    $ObjectID 1
  }
  System {
    Name "PeriodicMdl"
    Block {
      BlockType Constant
      Name "Source"
      SID "11"
      Ports [0, 1]
      Position [0, 0, 20, 20]
      Value "2"
      SampleTime "0.25"
      OutDataTypeStr "double"
    }
    Block {
      BlockType Gain
      Name "Gain"
      SID "22"
      Ports [1, 1]
      Position [100, 0, 120, 20]
      Gain "-3"
      SampleTime "-1"
      OutDataTypeStr "double"
      ParamDataTypeStr "Inherit: Same as input"
      Multiplication "Element-wise(K.*u)"
    }
    Block {
      BlockType Scope
      Name "Scope"
      SID "33"
      Ports [1]
      Position [200, 0, 220, 20]
      NumInputPorts "1"
      SampleTime "0.25"
      SampleInput on
    }
    Line {
      SrcBlock "Source"
      SrcPort 1
      DstBlock "Gain"
      DstPort 1
    }
    Line {
      SrcBlock "Gain"
      SrcPort 1
      DstBlock "Scope"
      DstPort 1
    }
  }
}
"#;

const GRAPH: &str = "ruat-graph 1\ntime 0.25 0.75\nsolver discrete\nblock Source constant 1 2\nblock Gain gain 1 -3\nblock Scope scope 1\nwire Source.0 Gain.0\nwire Gain.0 Scope.0\n";
const CANVAS: &str = "ruat-graph-document 1\nnext 4 3\ntime 0.25 0.75\nsolver discrete\nnode 1 0 0 Source constant 1 2\nnode 2 192 0 Gain gain 1 -3\nnode 3 384 0 Scope scope 1\nconnection 1 1 0 2 0\nconnection 2 2 0 3 0\n";

#[test]
fn classic_profile_projects_only_native_graph_and_canvas() {
    let input = Mdl::decode(PRIMARY.as_bytes()).unwrap();
    let inspection = input.inspection();
    assert!(inspection.contains(r#""status":"supported""#));
    assert!(
        inspection
            .contains(r#""name":"Source","sid":"11","native_name":"Source","native_node_id":1"#)
    );
    assert!(inspection.contains(r#""ports_raw":"[0, 1]""#));
    let (archive, import) = input.into_import().unwrap();
    assert!(import.contains(r#""status":"imported""#));
    let r = EngineeringProject::open(&archive).unwrap();
    assert_eq!(r.source(), GRAPH);
    assert_eq!(r.assets().get(Asset::Canvas), Some(CANVAS));
    assert_eq!(r.canvas_check(), CanvasCheck::Matched);
    assert_eq!(r.assets().iter().count(), 2);
    assert!(r.evidence().is_none());
    let y = r.run().unwrap();
    assert_eq!(y.exit(), 3);
    assert_eq!(y.waves.time(), &[0., 0.25, 0.5, 0.75]);
    assert_eq!(y.waves.signal("Scope").unwrap().values(), &[-6.; 4]);
    let bom_crlf = format!("\u{feff}{}", PRIMARY.replace('\n', "\r\n"));
    let imported = Mdl::decode(bom_crlf.as_bytes())
        .unwrap()
        .into_import()
        .unwrap();
    assert_eq!(imported.0, archive);
}

#[test]
fn unknowns_and_executable_bodies_are_inert_and_structural_tails_are_kept() {
    let exotic = PRIMARY
        .replace("  Version 7.8", "  InitFcn \"throw if evaluated\"\n  MatData \"opaque part\" \"other piece\"\n  Version 7.8")
        .replace("      DstBlock \"Gain\"\n      DstPort 1",
                 "      Branch { DstBlock \"Gain\" DstPort 1 }\n      Branch { DstBlock \"Scope\" DstPort 1 }");
    let decoded = Mdl::decode(exotic.as_bytes()).unwrap();
    let report = decoded.inspection();
    assert!(report.contains(r#""status":"inspect_only""#));
    assert!(report.contains(r#""code":"MDL_EXECUTABLE""#));
    assert!(report.contains(r#""key":"InitFcn","raw":null"#));
    assert!(report.contains(r#""key":"MatData","raw":null"#));
    assert!(!report.contains("throw if evaluated"));
    assert!(!report.contains("opaque part"));
    assert!(report.contains(
        r#""source":{"block":"Source","port":1},"destination":{"block":"Scope","port":1}"#
    ));
    match decoded.into_import() {
        Err(e) => assert!(e.starts_with("P_MDL_UNSUPPORTED ")),
        Ok(_) => panic!("inert source was imported"),
    }
}

#[test]
fn byte_span_retains_classic_utf8_and_component_errors_are_named() {
    let fixture = b"\xef\xbb\xbf# metadata\r\nModel { Name \"Preview\"\r\nSystem { Block { Name \"Two\\nLines\" BlockType Delay SID \"8\" } }\r\n}\r\n";
    let d = Mdl::decode(fixture).unwrap();
    assert!(d.inspection().contains(r#""bom":true"#));
    assert!(d.inspection().contains(r#""name":"Two\u000aLines""#));
    assert!(d.inspection().contains(r#""line":2,"column":1"#));
    assert!(d.inspection().contains(r#""code":"MDL_BLOCK""#));
    for (bad, code) in [
        (b"PK\x03\x04\xff".as_slice(), "P_MDL_FORMAT"),
        (b"Model { Name \"x\\q\" }".as_slice(), "P_MDL_SYNTAX"),
        (b"Model { Name \"x\"\r }".as_slice(), "P_MDL_ENCODING"),
        (
            b"Model { System { Block { Name \"x\" Name \"y\" BlockType Gain } } }".as_slice(),
            "P_MDL_STRUCTURE",
        ),
    ] {
        match Mdl::decode(bad) {
            Err(e) => assert!(e.starts_with(code), "{e}"),
            Ok(_) => panic!("malformed input was accepted"),
        }
    }
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn actual_new_only_cli_reopens_a_moved_native_project_in_a_fresh_process() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let p = Scratch(std::env::temp_dir().join(format!(
        "ruat-mdl-focused-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&p.0).unwrap();
    fs::write(p.0.join("original.mdl"), PRIMARY).unwrap();
    let invoke = |cwd: &Path, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ruat"))
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap()
    };
    let clean = invoke(
        &p.0,
        &["model-exchange", "import", "original.mdl", "project.ruaw"],
    );
    assert_eq!(clean.status.code(), Some(0), "{:?}", clean.stdout);
    assert!(clean.stderr.is_empty());
    let original = fs::read(p.0.join("project.ruaw")).unwrap();
    let duplicate = invoke(
        &p.0,
        &["model-exchange", "import", "original.mdl", "project.ruaw"],
    );
    assert_eq!(duplicate.status.code(), Some(2));
    assert!(
        String::from_utf8(duplicate.stdout)
            .unwrap()
            .contains("P_MDL_DEST")
    );
    assert_eq!(fs::read(p.0.join("project.ruaw")).unwrap(), original);
    let fresh = p.0.join("fresh");
    fs::create_dir(&fresh).unwrap();
    fs::rename(p.0.join("project.ruaw"), fresh.join("moved.ruaw")).unwrap();
    let run = invoke(&fresh, &["workbench", "run", "moved.ruaw", "result"]);
    assert_eq!(run.status.code(), Some(3), "{:?}", run.stdout);
    let waves = fs::read_to_string(fresh.join("result/waveforms.csv")).unwrap();
    assert_eq!(
        waves.lines().skip(1).collect::<Vec<_>>(),
        ["0,-6", "0.25,-6", "0.5,-6", "0.75,-6"]
    );
    assert_eq!(
        fs::read(p.0.join("original.mdl")).unwrap(),
        PRIMARY.as_bytes()
    );
}

#[test]
fn trailing_classic_matdata_is_inert_original_metadata_not_a_second_model() {
    let tail = "MatData { NumRecords 1 DataRecord { Payload \"opaque one\" \"opaque two\" } }";
    let input = format!("{PRIMARY}{tail}\n");
    let decoded = Mdl::decode(input.as_bytes()).unwrap();
    let inspection = decoded.inspection();
    assert!(inspection.contains(r#""status":"inspect_only""#));
    assert!(inspection.contains(r#""code":"MDL_EXECUTABLE""#));
    assert!(inspection.contains(&format!(
        r#""span":{{"start":0,"end":{},"line":1,"column":1}}"#,
        PRIMARY.trim_end().len()
    )));
    assert!(inspection.contains(&format!(
        r#"{{"key":"MatData","raw":null,"span":{{"start":{},"end":{},"line":{},"column":1}}}}"#,
        PRIMARY.len(),
        PRIMARY.len() + tail.len(),
        PRIMARY.lines().count() + 1
    )));
    assert!(!inspection.contains("opaque one"));
    assert!(!inspection.contains("opaque two"));
    assert!(
        decoded
            .into_import()
            .unwrap_err()
            .starts_with("P_MDL_UNSUPPORTED ")
    );
    for extension in [
        "AnotherGroup { Value 1 }",
        "MatData \"not a group\"",
        "MatData { DataRecord { Value 1 }",
        "MatData {} MatData {}",
        "MatData {} AnotherGroup {}",
    ] {
        let invalid = format!("{PRIMARY}{extension}\n");
        assert!(
            Mdl::decode(invalid.as_bytes())
                .unwrap_err()
                .starts_with("P_MDL_SYNTAX ")
        );
    }
}
