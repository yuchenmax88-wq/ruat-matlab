//! Repeatable kernel benchmarks. No timing threshold is a correctness test.
use ruat::{CsrMatrix, Interpolation, Matrix, Project, Waveforms, Workspace};
use std::{hint::black_box, time::Instant};
fn time(label: &str, mut f: impl FnMut() -> f64, expected: f64) {
    let mut us = Vec::new();
    for i in 0..35 {
        let start = Instant::now();
        let y = black_box(f());
        let dt = start.elapsed().as_secs_f64() * 1e6;
        assert!(
            (y - expected).abs() <= 1e-10 * expected.abs().max(1.),
            "{label} result: {y}"
        );
        if i >= 5 {
            us.push(dt)
        }
    }
    us.sort_by(f64::total_cmp);
    println!(
        "{label}: median_us={:.3} p95_us={:.3}",
        (us[14] + us[15]) / 2.,
        us[28]
    );
}
fn main() {
    println!(
        "RUAT {} {}-{} 5 warm-ups, 30 timed, debug_assertions={}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        cfg!(debug_assertions)
    );
    let a = Matrix::new(96, 96, vec![0.5; 96 * 96]).unwrap();
    time("dense 96x96", || a.product(&a).unwrap()[(95, 95)], 24.);
    time(
        "complex RC 101",
        || {
            let mut w = Workspace::default();
            w.eval(include_str!("frequency.m")).unwrap();
            w.get("gain").unwrap().values()[20]
        },
        0.5f64.sqrt(),
    );
    let n = 1000;
    let mut entries = vec![];
    for i in 0..n {
        entries.push((i, i, 2.));
        if i != 0 {
            entries.extend([(i - 1, i, -1.), (i, i - 1, -1.)])
        }
    }
    let sparse = CsrMatrix::from_triplets(n, n, &entries).unwrap();
    let x = Matrix::new(n, 1, vec![1.; n]).unwrap();
    println!(
        "tridiagonal n={n}, nnz={}, CSR buffers={} bytes, dense equivalent={} bytes",
        sparse.nnz(),
        sparse.storage_bytes(),
        n * n * 8
    );
    time("sparse product", || sparse.product(&x).unwrap()[(0, 0)], 1.);
    let p = Project::parse(include_str!("../projects/filter.ruat")).unwrap();
    time(
        "compiled RC 501",
        || p.run().unwrap().traces[0].values[500],
        5. * (1. - (-5f64).exp()),
    );
    let w = Waveforms::from_run(&p.run().unwrap()).unwrap();
    let s = w.signal("Vc").unwrap();
    time(
        "resample 501",
        || s.resample(s.time(), Interpolation::Linear).unwrap()[0],
        0.,
    );
}
