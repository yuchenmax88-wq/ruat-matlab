use ruat::{Catalog, Matrix, Model, Workspace};
use std::{fs, process::Command};

fn ws(s: &str) -> Workspace {
    let mut w = Workspace::default();
    w.eval(s).unwrap();
    w
}
fn close(m: &Matrix, expected: &[f64]) {
    assert_eq!(m.values().len(), expected.len());
    for (x, y) in m.values().iter().zip(expected) {
        assert!((x - y).abs() <= 1e-12 + 1e-11 * y.abs(), "{x} vs {y}");
    }
}
#[test]
fn pivot_multiple_rhs() {
    let w = ws(include_str!("../examples/solve.m"));
    close(w.get("X").unwrap(), &[1., 2., 1., 2.]);
    close(w.get("residual").unwrap(), &[0.; 4])
}
#[test]
fn qr_fit_to_simulation() {
    let w = ws(include_str!("../examples/fit.m"));
    close(w.get("Rfit").unwrap(), &[1000.]);
    close(w.get("rmse").unwrap(), &[0.00008f64.sqrt()]);
    let mut db = Catalog::parse(include_str!("../data/catalog.tsv")).unwrap();
    w.bind(&mut db, "R1k", "Rfit").unwrap();
    let run = Model::parse(&db, include_str!("../projects/rc.ruat"))
        .unwrap()
        .run()
        .unwrap();
    assert_eq!(run.status(), "pass");
    assert_eq!(run.bindings[1].source, "workspace/Rfit");
    assert!(w.bind(&mut db, "R1k", "I").is_err());
}
#[test]
fn qr_residual_is_orthogonal() {
    let w = ws("A=[1 1;1 2;1 3;1 4];B=[0 4;2 2;1 8;7 6];X=A\\B;E=A'*(B-A*X);");
    close(w.get("E").unwrap(), &[0.; 4]);
    close(w.get("X").unwrap(), &[-2.5, 2., 2., 1.2]);
}
#[test]
fn scaled_qr() {
    for scale in [1e-200, 1e200] {
        let a = Matrix::new(3, 1, vec![scale, scale * 2., scale * 3.]).unwrap();
        let b = Matrix::new(3, 1, vec![scale * 2., scale * 4., scale * 6.]).unwrap();
        close(&a.solve(&b).unwrap(), &[2.])
    }
}
#[test]
fn singular_near_singular_and_rank_deficient() {
    for s in [
        "[1 2;2 4]\\[1;2]",
        "[1 1;1 1.000000000000001]\\[1;2]",
        "[0 0;0 0]\\[1;1]",
        "[1 1;2 2;3 3]\\[2;3;4]",
        "[1 2 3;3 4 5]\\[1;2]",
    ] {
        assert!(Workspace::default().eval(s).is_err(), "{s}");
    }
}
#[test]
fn script_indices_are_column_major() {
    let w = ws("M=[1 2 3;4 5 6]; col=M(:,2); row=M(2,:); seq=M(:); a=M(3); b=M(2,3);");
    for (name, v) in [
        ("col", &[2., 5.][..]),
        ("row", &[4., 5., 6.]),
        ("seq", &[1., 4., 2., 5., 3., 6.]),
        ("a", &[2.]),
        ("b", &[6.]),
    ] {
        close(w.get(name).unwrap(), v)
    }
}
#[test]
fn functions_and_operators() {
    let w = ws(
        "A=[1 2;3 4]; a=A^2; b=A.^2; c=inv(A)*A; d=mean(A); e=sum(A'); f=(2.*A)./A; g=-2^2; h=2^-3; k=5e-1-0.5;",
    );
    for (key, v) in [
        ("a", &[7., 10., 15., 22.][..]),
        ("b", &[1., 4., 9., 16.]),
        ("c", &[1., 0., 0., 1.]),
        ("d", &[2., 3.]),
        ("e", &[3., 7.]),
        ("f", &[2.; 4]),
        ("g", &[-4.]),
        ("h", &[0.125]),
        ("k", &[0.]),
    ] {
        close(w.get(key).unwrap(), v)
    }
}
#[test]
fn generated_signal_matches_formula() {
    let w = ws(include_str!("../examples/signal.m"));
    let y = w.get("y").unwrap();
    assert_eq!(y.dims(), (1, 601));
    for (i, &value) in y.values().iter().enumerate() {
        let t = i as f64 / 150.;
        assert!((value - (-0.8 * t).exp() * (std::f64::consts::PI * 3. * t).sin()).abs() < 1e-12)
    }
}
#[test]
fn invalid_inputs_are_rejected() {
    for s in [
        "[1 2]+[1;2]",
        "[1 2]*[1 2]",
        "[1 2;3]",
        "[1,]",
        "1/0",
        "sin(",
        "sqrt(-1)",
        "x=1;x(2)",
        "x=1;x(0)",
        "x=ones(1e20)",
        "a=eye(5000)",
        "a=1e500",
        "x=system('pwd')",
        "unknown",
        "ones(2) / eye(2)",
    ] {
        assert!(Workspace::default().eval(s).is_err(), "{s}");
    }
}
#[test]
fn execution_rolls_back() {
    let mut w = ws("x=3");
    assert!(w.eval("x=7; a=8;\nb=1/0;").unwrap_err().contains("line 2"));
    assert_eq!(w.history(), ["x=3"]);
    close(w.get("x").unwrap(), &[3.]);
    assert!(w.get("a").is_err());
    assert_eq!(w.eval("b=2; x*b").unwrap(), ["ans =\n6"]);
}
#[test]
fn csv_roundtrip() {
    let m = Matrix::from_csv("\u{feff}1,2.5\r\n-3,4e-6\r\n").unwrap();
    assert_eq!(Matrix::from_csv(&m.csv()).unwrap(), m);
    for x in ["", "1,\n", "NaN", "1,2\n3", "time,V\n0,1", "inf"] {
        assert!(Matrix::from_csv(x).is_err())
    }
}
#[test]
fn command_line_roundtrip() {
    let dir = std::env::temp_dir().join(format!(
        "ruat-calc-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("data.csv"), "1,4\n2,8\n3,12\n").unwrap();
    fs::write(dir.join("read.m"), "x=data(:,1)\\data(:,2);").unwrap();
    let cmd = || {
        Command::new(env!("CARGO_BIN_EXE_ruat"))
            .current_dir(&dir)
            .args(["calc", "read.m", "res", "data.csv"])
            .output()
            .unwrap()
    };
    let first = cmd();
    assert!(first.status.success());
    assert_eq!(
        String::from_utf8(first.stdout).unwrap().trim_end(),
        fs::read_to_string(dir.join("res/workspace.json")).unwrap()
    );
    close(
        &Matrix::from_csv(&fs::read_to_string(dir.join("res/001_x.csv")).unwrap()).unwrap(),
        &[4.],
    );
    assert_eq!(cmd().status.code(), Some(2));
    fs::remove_dir_all(dir).unwrap()
}
#[test]
fn bind_cli_preserves_baseline() {
    let out = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args([
            "run",
            "data/catalog.tsv",
            "projects/rc.ruat",
            "--bind",
            "examples/fit.m",
            "R1k",
            "Rfit",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("workspace/Rfit")
    );
}
