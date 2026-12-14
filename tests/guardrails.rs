use ruat::{Catalog, Model, report};
const DATA: &str = include_str!("../data/catalog.tsv");
const RC: &str = include_str!("../projects/rc.ruat");
fn rejects(from: &str, to: &str, why: &str) {
    let db = Catalog::parse(DATA).unwrap();
    let problem = Model::parse(&db, &RC.replace(from, to)).unwrap_err();
    assert!(problem.contains(why), "{problem}");
}
#[test]
fn catalog_errors() {
    for row in [
        "R1k\t1\tohm\tdemo",
        "R\t0\tohm\tx",
        "R\t-1\tF\tx",
        "a\t1\tH\t",
        "a\tNaN\tV\tx",
        "bad",
        "a\t1\tmm\ty",
    ] {
        assert!(Catalog::parse(&format!("{DATA}{row}")).is_err(), "{row}");
    }
}
#[test]
fn mismatched_dimensions() {
    rejects("Vin - Vc", "R - Vc", "matching units");
    rejects("I / C", "I / R", "unit mismatch");
    rejects("trace I A", "trace I V", "unit mismatch");
}
#[test]
fn duplicate_and_missing() {
    rejects("V5", "V6", "no catalog entry");
    rejects("rate Vc = I / C", "", "missing rate");
    rejects("let I", "let Vc", "duplicate variable");
    rejects("Vin - Vc", "Vin - Unknown", "unknown");
    rejects("state Vc", "state t", "duplicate");
}
#[test]
fn invalid_limits() {
    rejects("1e-5 500", "1e-5 100001", "out of range");
    rejects("1e-5 500", "0 500", "out of range");
    rejects("1e-5 500", "1e-5 50", "beyond");
    rejects("1e-13", "-0.01", "negative tolerance");
    rejects("Vin - Vc", &format!("{}Vin", "(".repeat(60)), "nested");
    rejects("Vin - Vc", "Vin - Vc)", "unexpected");
}
#[test]
fn zero_division() {
    let m = Model::parse(
        &Catalog::parse(DATA).unwrap(),
        &RC.replace("/ R", "/ (R - R)"),
    )
    .unwrap();
    assert!(m.run().unwrap_err().contains("division by zero"))
}
#[test]
fn windows_files() {
    let db = Catalog::parse(&format!("\u{feff}{}", DATA.replace('\n', "\r\n"))).unwrap();
    let run = Model::parse(&db, &RC.replace('\n', "\r\n"))
        .unwrap()
        .run()
        .unwrap();
    assert_eq!(run.status(), "pass")
}
#[test]
fn report_escape() {
    let db = Catalog::parse(&DATA.replace("ideal-demo-v1", "<img>\"")).unwrap();
    let run = Model::parse(&db, RC).unwrap().run().unwrap();
    let view = report::html(&run, "<script>");
    assert!(!view.contains("<img>") && !view.contains("<script>"));
    assert_eq!(report::quote("a\n\""), r#""a\u000a\"""#);
}
#[test]
fn empty_model_returns_error() {
    assert!(Model::default().run().is_err());
}
