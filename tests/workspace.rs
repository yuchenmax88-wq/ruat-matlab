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

#[test]
fn bare_end_resolves_after_arity_and_uses_native_column_major_indexing() {
    let w = ws(
        "A=[11 12 13;21 22 23]; linear=A(end); row=A(end,:); col=A(:,end); last=A(end,end); ordinary=A(:);",
    );
    for (key, dims, values) in [
        ("linear", (1, 1), &[23.][..]),
        ("row", (1, 3), &[21., 22., 23.]),
        ("col", (2, 1), &[13., 23.]),
        ("last", (1, 1), &[23.]),
        ("ordinary", (6, 1), &[11., 21., 12., 22., 13., 23.]),
    ] {
        let m = w.get(key).unwrap();
        assert_eq!(m.dims(), dims);
        assert_eq!(m.values(), values);
    }
}

#[test]
fn bare_end_selects_both_complex_planes_and_bound_end_stays_an_ordinary_name() {
    let w = ws(
        "Z=complex([11 12 13;21 22 23],[39 38 37;36 35 34]); r=Z(end,:); c=Z(:,end); l=Z(end); end=1; endPrefix=2; x=Z(:,end+endPrefix); y=end+7; n=Z(end);",
    );
    for (key, dims, re, im) in [
        ("r", (1, 3), &[21., 22., 23.][..], &[36., 35., 34.][..]),
        ("c", (2, 1), &[13., 23.], &[37., 34.]),
        ("l", (1, 1), &[23.], &[34.]),
        ("x", (2, 1), &[13., 23.], &[37., 34.]),
        ("n", (1, 1), &[11.], &[39.]),
    ] {
        let x = w.numeric(key).unwrap();
        assert_eq!(x.dims(), dims);
        assert_eq!(x.real().values(), re);
        assert_eq!(x.imaginary().unwrap().values(), im);
    }
    assert_eq!(w.get("y").unwrap().values(), &[8.]);
}

#[test]
fn contextual_end_refusals_report_original_ascii_span_and_roll_back() {
    let mut w = ws("A=[11 12 13;21 22 23]; B=[1 2]; guard=3;");
    let before = w.json();
    let log = w.history().to_vec();
    for (expression, code, detail) in [
        (
            "end",
            "P_END_CONTEXT",
            "unbound end is only supported as a whole array selector",
        ),
        (
            "sin(end)",
            "P_END_CONTEXT",
            "unbound end is only supported as a whole array selector",
        ),
        (
            "A(end+1)",
            "P_END_SELECTOR",
            "unbound end must be a bare, non-nested array selector",
        ),
        (
            "A(end-1)",
            "P_END_SELECTOR",
            "unbound end must be a bare, non-nested array selector",
        ),
        (
            "A(1+end)",
            "P_END_SELECTOR",
            "unbound end must be a bare, non-nested array selector",
        ),
        (
            "A((end))",
            "P_END_SELECTOR",
            "unbound end must be a bare, non-nested array selector",
        ),
        (
            "A(B(end))",
            "P_END_SELECTOR",
            "unbound end must be a bare, non-nested array selector",
        ),
        (
            "A(sin(end))",
            "P_END_SELECTOR",
            "unbound end must be a bare, non-nested array selector",
        ),
        (
            "A(1:end)",
            "P_END_SELECTOR",
            "unbound end must be a bare, non-nested array selector",
        ),
        (
            "A(1,1,end)",
            "P_END_ARITY",
            "bare end requires one or two array selectors",
        ),
    ] {
        let line = format!(" \t skipped=8; \t fresh={expression};");
        let start = line.find("end").unwrap() + 1;
        let stop = start + 3;
        let script = format!("guard=9;\n{line}");
        assert_eq!(
            w.eval(&script).unwrap_err(),
            format!("line 2: {code} columns {start}..{stop}: {detail}"),
        );
        assert_eq!(w.json(), before);
        assert_eq!(w.history(), log.as_slice());
        assert!(!w.variables().contains_key("fresh"));
        assert!(!w.variables().contains_key("skipped"));
    }
}

#[test]
fn original_index_and_unrelated_name_diagnostics_remain_unchanged() {
    let mut w = ws("A=[11 12 13;21 22 23];");
    for (expression, message) in [
        ("A(0)", "expected integer in 1..100000"),
        ("A(7)", "index out of range (1-based)"),
        ("A(endPrefix)", "unknown variable endPrefix"),
        ("end(1)", "unsupported function or shape: end"),
        (r#"A("end")"#, "expected expression"),
    ] {
        assert_eq!(
            w.eval(expression).unwrap_err(),
            format!("line 1: {message}"),
        );
    }
}
