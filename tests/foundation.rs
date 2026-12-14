use ruat::{Database, Project, Workspace};
use std::process::Command;

fn cli(args: &[&str], code: i32) -> String {
    let r = Command::new(env!("CARGO_BIN_EXE_ruat"))
        .args(args)
        .output()
        .unwrap();
    let s = String::from_utf8(r.stdout).unwrap();
    assert_eq!(r.status.code(), Some(code), "{s}");
    s
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() < 1e-12 * y.abs().max(1.), "{x} vs {y}")
}
#[test]
fn complex_rc_frequency_response() {
    let mut w = Workspace::default();
    w.eval(
        "w=[0 1000 2000]; H=1./(1+1i*w*0.001); gain=abs(H); phase=angle(H); a=real(H); b=imag(H);",
    )
    .unwrap();
    for (k, x) in [0_f64, 1., 2.].into_iter().enumerate() {
        close(w.get("gain").unwrap().values()[k], 1. / x.hypot(1.));
        close(w.get("phase").unwrap().values()[k], -x.atan());
        close(w.get("a").unwrap().values()[k], 1. / (1. + x * x));
        close(w.get("b").unwrap().values()[k], -x / (1. + x * x));
    }
    assert!(w.get("H").is_err());
    assert!(w.json().contains("\"imag\":"));
    assert!(w.encode().starts_with("ruat-workspace 2\n"));
    let w2 = Workspace::parse(&w.encode()).unwrap();
    assert_eq!(w.variables(), w2.variables());
    let p = Project::parse(include_str!("../projects/filter.ruat"))
        .unwrap()
        .with_workspace(w);
    assert_eq!(
        Project::parse(&p.encode())
            .unwrap()
            .workspace()
            .unwrap()
            .json(),
        w2.json()
    );
}
#[test]
fn conjugate_transpose_and_complex_solve() {
    let mut w = Workspace::default();
    w.eval("z=complex([1 2;3 4],[1 -1;2 0]); a=imag(z'); b=imag(z.'); c=imag(conj(z(:,1))); G=z'*z; d=real(G(1,1)); h=norm(z(:,1)); x=z\\[2;1]; e=abs(z*x-[2;1]); u=exp(i*pi); t=real(u);").unwrap();
    assert_eq!(w.get("a").unwrap().values(), &[-1., -2., 1., 0.]);
    assert_eq!(w.get("b").unwrap().values(), &[1., 2., -1., 0.]);
    assert_eq!(w.get("c").unwrap().values(), &[-1., -2.]);
    close(w.get("d").unwrap().scalar().unwrap(), 15.);
    close(w.get("h").unwrap().scalar().unwrap(), 15f64.sqrt());
    close(w.get("t").unwrap().scalar().unwrap(), -1.);
    for &x in w.get("e").unwrap().values() {
        close(x, 0.)
    }
}
#[test]
fn complex_scaled_division_and_rejection() {
    let mut w = Workspace::default();
    w.eval("z=complex([1e308 1e-308],[1e308 1e-308]); y=z./z; a=real(y); b=imag(y);")
        .unwrap();
    assert_eq!(w.get("a").unwrap().values(), &[1., 1.]);
    assert_eq!(w.get("b").unwrap().values(), &[0., 0.]);
    let saved = w.encode();
    for bad in [
        "z=1i/0",
        "x=complex([1 2],[1;2])",
        "x=complex(1i,2)",
        "x=1i; y=ones(x)",
        "x=complex(1,1)*1e308*2",
    ] {
        assert!(w.eval(bad).is_err(), "{bad}");
        assert_eq!(w.encode(), saved);
    }
    assert!(Workspace::parse("ruat-workspace 2\ncomplex\tz\t1\t1\t1\tNaN").is_err());
}
#[test]
fn engineering_conversions() {
    for (raw, from, to, want) in [
        ("1", "kOhm", "ohm", 1000.),
        ("2", "uF", "F", 2e-6),
        ("10", "mm", "m", 0.01),
        ("32", "degF", "degC", 0.),
        ("0", "degC", "K", 273.15),
        ("180", "deg", "rad", std::f64::consts::PI),
        ("1", "kg*m/s^2", "N", 1.),
        ("1", "kPa", "N/m^2", 1000.),
        ("1", "V*A", "W", 1.),
        ("1", "J/K", "W*s/K", 1.),
    ] {
        let s = cli(&["convert", raw, from, to], 0);
        let n = s
            .split_once("\"value\":")
            .unwrap()
            .1
            .split([',', '}'])
            .next()
            .unwrap();
        close(n.parse().unwrap(), want);
    }
    for (a, b) in [
        ("m", "s"),
        ("K", "kg"),
        ("degC/s", "K/s"),
        ("V^100", "V"),
        ("kmm", "m"),
    ] {
        cli(&["convert", "1", a, b], 2);
    }
}
#[test]
fn prefixed_device_and_grid_match_si() {
    let text =
        include_str!("../data/engineering.tsv").replace("R=1000:ohm;C=1e-6:F", "R=1:kohm;C=1:uF");
    let db = Database::parse(&text).unwrap();
    let model = include_str!("../models/rc.ruat").replace("trace Vc V", "trace Vc mV");
    let p = Project::pack(&db, &model, ["Stage=Filter@1", "Supply=V5@1"]).unwrap();
    let run = p.run().unwrap();
    close(run.traces[0].values[500], 4966.310264990419);
    let cases = p
        .sweep("Stage.R", "ohm", &ruat::Matrix::from_csv("1000").unwrap())
        .unwrap();
    close(cases[0][0].2, run.traces[0].values[500]);
    assert_eq!(run.bindings[1].unit, "kohm");
    assert_eq!(run.bindings[1].value, 1.);
}
#[test]
fn complex_principal_functions_and_powers() {
    let mut w = Workspace::default();
    w.eval("a=sqrt(complex(-4,0)); b=imag(a); c=log(complex(-1,0)); d=imag(c); y=1i^2; m=complex([1 2;0 1],1); f=m^(-1); e=abs(m*f-eye(2)); p=abs((m.^2)-(m.*m)); z=complex(5e-324,5e-324); q=real(z/z);").unwrap();
    for (k, expected) in [("b", 2.), ("d", std::f64::consts::PI), ("q", 1.)] {
        close(w.get(k).unwrap().scalar().unwrap(), expected)
    }
    close(w.numeric("y").unwrap().real().scalar().unwrap(), -1.);
    for k in ["e", "p"] {
        for &x in w.get(k).unwrap().values() {
            close(x, 0.)
        }
    }
    assert!(w.eval("a=log(0i)").is_err());
    assert!(w.eval("a=1i^0.5").is_err())
}
#[test]
fn seven_independent_dimensions_and_temperature_state() {
    use ruat::{Catalog, Model, Unit};
    for (i, name) in ["kg", "m", "s", "A", "K", "mol", "cd"]
        .into_iter()
        .enumerate()
    {
        let mut d = [0i16; 7];
        d[i] = 1;
        assert_eq!(Unit::parse(name).unwrap().dimension.exponents(), d)
    }
    let db =
        Catalog::parse("id\tvalue\tunit\tsource\nP\t1\tW\tdemo\nCapacity\t2\tJ/K\tdemo").unwrap();
    let m=Model::parse(&db,"ruat 1\nstep 0.1 20\nuse P P\nuse C Capacity\nstate T 20 degC\nrate T = P/C\ntrace T degF\ncheck T 20 69.8 1e-9").unwrap();
    let run = m.run().unwrap();
    assert_eq!(run.status(), "pass");
    close(run.traces[0].values[0], 68.);
    for bad in ["kg/", "m//s", "degF^2", "kg^65", "1/k1", "mmol*m^64*m"] {
        assert!(Unit::parse(bad).is_err(), "{bad}")
    }
}
#[test]
fn workspace_capacity_counts_both_parts_and_rolls_back() {
    let mut w = Workspace::default();
    w.eval("large=complex(ones(1,100000),2);").unwrap();
    assert!(w.eval("x=1").is_err());
    assert!(w.numeric("x").is_err());
    assert_eq!(w.numeric("large").unwrap().dims(), (1, 100000));
    let large = ruat::Matrix::from_csv("1").unwrap();
    assert!(ruat::Matrix::new(usize::MAX, 2, vec![]).is_err());
    assert!(
        large
            .product(&ruat::Matrix::new(2, 1, vec![1., 1.]).unwrap())
            .is_err()
    );
    let mut w = Workspace::default();
    w.eval("q=2").unwrap();
    let error = w.eval("q=9; a=eye(300); y=a^1024").unwrap_err();
    assert!(error.contains("script work"), "{error}");
    assert_eq!(w.get("q").unwrap().scalar().unwrap(), 2.);
}
#[test]
fn complex_qr_multiple_rhs_and_rank_failure() {
    let mut w = Workspace::default();
    w.eval("A=complex([1 0;0 1;1 1],[1 1;0 2;1 0]); B=complex([2 3;5 7],[1 -2;4 0]); X=A\\(A*B); e=abs(X-B);").unwrap();
    for &x in w.get("e").unwrap().values() {
        close(x, 0.)
    }
    assert!(w.eval("R=complex([1 1;1 1],1); x=R\\[1;1]").is_err());
    assert!(w.numeric("R").is_err());
}
#[test]
fn protect_snapshot_versions_and_extreme_inputs() {
    for s in [
        "ruat-workspace 1\ncomplex\tz\t1\t1\t0\t1",
        "ruat-workspace 2\ncomplex\tz\t1\t1\t0",
        "ruat-workspace 2\ncomplex\tz\t2\t1\t0,1\t1",
        "ruat-workspace 2\ncomplex\tz\t1\t1\t1\t1\nvar\tz\t1\t1\t3",
    ] {
        assert!(Workspace::parse(s).is_err())
    }
    let mut w =
        Workspace::parse("ruat-workspace 2\ncomplex\tz\t1\t1\t1\t1\nhistory\tx=1/0").unwrap();
    assert!(w.numeric("x").is_err());
    w.eval("z=abs(z)").unwrap();
    assert!(w.encode().starts_with("ruat-workspace 1\n"));
    assert_eq!(w.json().matches("\"schema\":1").count(), 1);
    assert!(ruat::Unit::parse("kV").unwrap().to_si(f64::MAX).is_err())
}
