//! Local end-to-end timings for a fixed workflow. No other product is invoked.
use std::{path::Path, process::Command, time::Instant};
fn main() {
    let bin = Path::new("target/release").join(format!("ruat{}", std::env::consts::EXE_SUFFIX));
    let mut ms = Vec::new();
    for i in 0..105 {
        let t = Instant::now();
        let run = Command::new(&bin)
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
            .expect("run cargo build --release first");
        let elapsed = t.elapsed().as_secs_f64() * 1e3;
        assert!(run.status.success());
        assert!(
            String::from_utf8(run.stdout)
                .unwrap()
                .contains("\"status\":\"pass\"")
        );
        if i >= 5 {
            ms.push(elapsed)
        }
    }
    ms.sort_by(f64::total_cmp);
    println!(
        "100 launches after 5 warm-ups, milliseconds, median {:.3}, p95 {:.3}",
        (ms[49] + ms[50]) * 0.5,
        ms[94]
    );
}
