use ruat::physics::{Physics, PhysicsRun};
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const RC: &str = "ruat-physics 1
time 1e-5 s 0.005 s
ground G
node Supply
node Sense
voltage Drive Supply G 5 V
resistor R Supply Sense 1000 ohm
capacitor C Sense G 1e-6 F 0 V
";
const RL: &str = "ruat-physics 1
time 5e-5 s 0.025003 s
ground G
node Supply
node Sense
voltage Drive Supply G 12 V
resistor R Supply Sense 10 ohm
inductor L Sense G 0.05 H -0.6 A
";
const LC: &str = "ruat-physics 1
time 5e-6 s 0.012503 s
ground G
node Tank
capacitor C Tank G 1e-4 F 1.25 V
inductor L Tank G 0.01 H -0.075 A
";
const SERIES: &str = "ruat-physics 1
time 1e-5 s 0.015003 s
ground G
node Supply
node A
node B
voltage Drive Supply G 5 V
resistor R Supply A 20 ohm
inductor L A B 0.01 H 0 A
capacitor C B G 1e-4 F 0 V
";
const HEADER: &str =
    "time_s,Vc_V,IL_A,IC_A,VL_V,E_source_J,E_resistor_J,E_capacitor_J,E_inductor_J,E_balance_J";

fn run(text: &str) -> PhysicsRun {
    Physics::parse(text).unwrap().simulate().unwrap()
}
fn err(text: &str) -> String {
    Physics::parse(text).and_then(|v| v.simulate()).unwrap_err()
}
fn channel<'a>(r: &'a PhysicsRun, n: &str) -> &'a [f64] {
    r.waves.signal(n).unwrap().values()
}
fn near(observed: f64, expected: f64, tolerance: f64) {
    assert!(
        (observed - expected).abs() <= tolerance,
        "{observed:.16e} vs {expected:.16e} (abs {tolerance:e})"
    );
}

#[test]
fn rc_and_rl_use_oriented_states_and_signed_integrated_work() {
    let rc = run(RC);
    assert_eq!(rc.waves.csv().lines().next(), Some(HEADER));
    assert_eq!(rc.waves.time().len(), 501);
    assert!(rc.json().contains(r#""variant":"dynamic_rc""#));
    assert!(rc.json().contains(r#""inductor":null"#));
    for (i, &t) in rc.waves.time().iter().enumerate() {
        let d = (-t / 0.001).exp();
        let v = 5. * (1. - d);
        let heat = 0.025 * 0.001 * (1. - d * d) / 2.;
        near(channel(&rc, "Vc")[i], v, 1e-8);
        near(channel(&rc, "IC")[i], 0.005 * d, 1e-10);
        near(channel(&rc, "E_source")[i], 0.025 * 0.001 * (1. - d), 1e-10);
        near(channel(&rc, "E_resistor")[i], heat, 1e-10);
        near(channel(&rc, "E_capacitor")[i], 0.5e-6 * v * v, 1e-10);
        assert_eq!(channel(&rc, "IL")[i], 0.);
        assert_eq!(channel(&rc, "VL")[i], 0.);
    }
    let rl = run(RL);
    assert_eq!(rl.waves.time().last().copied(), Some(0.025003));
    assert!(rl.json().contains(r#""capacitor":null"#));
    for (i, &t) in rl.waves.time().iter().enumerate() {
        let d = (-t / 0.005).exp();
        let current = 1.2 - 1.8 * d;
        let heat = 10. * (1.44 * t - 4.32 * 0.005 * (1. - d) + 3.24 * 0.005 * (1. - d * d) / 2.);
        near(channel(&rl, "IL")[i], current, 1e-9);
        near(channel(&rl, "VL")[i], 18. * d, 1e-8);
        near(
            channel(&rl, "E_source")[i],
            12. * (1.2 * t - 1.8 * 0.005 * (1. - d)),
            1e-10,
        );
        near(channel(&rl, "E_resistor")[i], heat, 1e-10);
        near(
            channel(&rl, "E_inductor")[i],
            0.025 * current * current,
            1e-10,
        );
        assert_eq!(channel(&rl, "Vc")[i], 0.);
    }
    assert!(channel(&rl, "E_source").iter().any(|&x| x < 0.));
}

#[test]
fn grounded_lossless_parallel_and_critical_series_are_independently_analytic() {
    let lc = run(LC);
    for (i, &t) in lc.waves.time().iter().enumerate() {
        let z = 1000. * t;
        let expected_v = 1.25 * z.cos() + 0.75 * z.sin();
        let expected_i = -0.075 * z.cos() + 0.125 * z.sin();
        near(channel(&lc, "Vc")[i], expected_v, 1e-8);
        near(channel(&lc, "IL")[i], expected_i, 1e-9);
        near(channel(&lc, "IC")[i], -expected_i, 1e-9);
        near(channel(&lc, "E_balance")[i], 0., 1e-10);
    }
    assert!(
        lc.audit_csv()
            .contains("0,branch,C,Tank,G,1.25,0.075,0.09375\n")
    );
    assert!(
        lc.audit_csv()
            .contains("0,branch,L,Tank,G,1.25,-0.075,-0.09375\n")
    );
    let series = run(SERIES);
    for (i, &t) in series.waves.time().iter().enumerate() {
        let z = 1000. * t;
        near(
            channel(&series, "Vc")[i],
            5. * (1. - (1. + z) * (-z).exp()),
            1e-8,
        );
        near(channel(&series, "IL")[i], 0.5 * z * (-z).exp(), 1e-9);
        near(channel(&series, "E_balance")[i], 0., 1e-10);
    }
}

#[test]
fn capacity_units_topology_and_timestep_reject_without_bypass() {
    for (input, token) in [
        (RC.replace("time 1e-5", "time 0"), "P_TIME"),
        (RC.replace("time 1e-5", "time 0.001"), "P_STEP"),
        (RC.replace("1000 ohm", "-2 ohm"), "P_RANGE"),
        (RC.replace("1e-6 F", "1e-6 H"), "P_UNIT"),
        (RC.replace("1e-6 F", "1e-333 F"), "P_NUMERIC"),
        (format!("{RC}capacitor Other Sense G 1 F 0 V\n"), "P_LIMIT"),
        (format!("{RC}node Unanchored\n"), "P_FLOATING"),
        (format!("{RC}voltage Extra Supply G 0 V\n"), "P_SOURCE_LOOP"),
        (
            RC.replace("C Sense G 1e-6 F 0 V", "C Supply G 1e-6 F 0 V"),
            "P_INITIAL C",
        ),
        (
            RC.replace("C Sense G 1e-6 F 0 V", "C Supply G 1e-6 F 5 V"),
            "P_CAP_CONSTRAINT C",
        ),
        (
            RL.replace(
                "resistor R Supply Sense 10 ohm",
                "resistor R Supply G 10 ohm",
            ),
            "P_INITIAL L",
        ),
        (
            RL.replace(
                "resistor R Supply Sense 10 ohm",
                "resistor R Supply G 10 ohm",
            )
            .replace("-0.6 A", "0 A"),
            "P_INDUCTOR_CONSTRAINT L",
        ),
    ] {
        let found = err(&input);
        assert!(found.contains(token), "{found:?} vs {token:?}");
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);
fn scratch() -> PathBuf {
    loop {
        let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "ruat-recovery-dc-test-{}-{ticket}",
            std::process::id()
        ));
        match std::fs::create_dir(&p) {
            Ok(()) => return p,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("scratch: {e}"),
        }
    }
}

#[test]
fn real_cli_publishes_exact_own_results_and_never_overwrites() {
    let p = scratch();
    let src = p.join("rc.physics");
    let dest = p.join("new");
    std::fs::write(&src, RC).unwrap();
    let invoke = |input: &std::path::Path, output: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_ruat"))
            .arg("physics")
            .arg(input)
            .arg(output)
            .output()
            .unwrap()
    };
    let got = invoke(&src, &dest);
    assert_eq!(got.status.code(), Some(3));
    assert!(got.stderr.is_empty());
    let r = run(RC);
    assert_eq!(got.stdout, format!("{}\n", r.json()).as_bytes());
    assert_eq!(
        std::fs::read(dest.join("result.json")).unwrap(),
        r.json().as_bytes()
    );
    assert_eq!(
        std::fs::read(dest.join("audit.csv")).unwrap(),
        r.audit_csv().as_bytes()
    );
    assert_eq!(
        std::fs::read(dest.join("waveforms.csv")).unwrap(),
        r.waves.csv().as_bytes()
    );
    let mut expected = got.stdout.clone();
    expected.pop();
    let refused = invoke(&src, &dest);
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        String::from_utf8(refused.stdout)
            .unwrap()
            .contains("P_OUTPUT")
    );
    assert_eq!(std::fs::read(dest.join("result.json")).unwrap(), expected);
    let malformed = p.join("bad.physics");
    let blocked = p.join("never-created");
    std::fs::write(&malformed, RC.replace("time 1e-5", "time 0")).unwrap();
    assert_eq!(invoke(&malformed, &blocked).status.code(), Some(2));
    assert!(!blocked.exists());
}
