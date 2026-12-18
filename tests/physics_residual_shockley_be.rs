use ruat::physics::{Physics, PhysicsRun};

const DECK: &str = "ruat-physics 1
analysis residual-be
time .125 s .34375 s
ground GND
node P
node B
node N
node A
voltage Upper P GND 2 V
voltage Lower N GND 1 V
resistor RA P A 1 ohm
resistor RB B N 3 ohm
capacitor Cap A B .03125 F 0 V
diode D A B 2.5e-10 A .025 V
";

fn run(deck: &str) -> PhysicsRun {
    Physics::parse(deck).unwrap().simulate().unwrap()
}

fn error(deck: &str) -> String {
    Physics::parse(deck).and_then(|p| p.simulate()).unwrap_err()
}

fn sample(run: &PhysicsRun, name: &str, k: usize) -> f64 {
    run.waves.signal(name).unwrap().values()[k]
}

fn near(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 2e-12 + 2e-10 * b.abs(),
        "{a:.17e} versus {b:.17e}"
    );
}

#[test]
fn shared_implicit_rc_solves_raw_be_and_keeps_true_diode_heat_separate() {
    let r = run(DECK);
    assert_eq!(r.waves.time(), &[0., 0.125, 0.25, 0.34375]);
    assert_eq!(
        r.waves.csv().lines().next().unwrap(),
        "time_s,step_s,Vc_V,Ic_A,Vd_V,Id_A,E_source_delivered_J,E_resistor_J,E_diode_J,E_capacitor_J,E_BE_numerical_dissipation_J,E_balance_J"
    );
    assert!(
        r.json()
            .contains(r#""kind":"terminal_residual_be_shockley_newton""#)
    );
    assert!(r.json().contains(r#""inductor":null"#));
    let (mut old, mut sum_d, mut sum_r, mut sum_s, mut sum_n, mut time) = (0., 0., 0., 0., 0., 0.);
    for (k, &t) in r.waves.time().iter().enumerate() {
        let h = t - time;
        let v = sample(&r, "Vc", k);
        let ic = sample(&r, "Ic", k);
        let vd = sample(&r, "Vd", k);
        let id = sample(&r, "Id", k);
        near(v, vd);
        near(id, 2.5e-10 * (vd / 0.025).exp_m1());
        let j = ic + id;
        near(v + 4. * j, 1.);
        near(v - old, h / 0.03125 * ic);
        sum_s += h * j;
        sum_r += h * 4. * j * j;
        sum_d += h * vd * id;
        sum_n += 0.5 * 0.03125 * (v - old) * (v - old);
        near(sample(&r, "E_source_delivered", k), sum_s);
        near(sample(&r, "E_resistor", k), sum_r);
        near(sample(&r, "E_diode", k), sum_d);
        near(sample(&r, "E_capacitor", k), 0.5 * 0.03125 * v * v);
        near(sample(&r, "E_BE_numerical_dissipation", k), sum_n);
        near(sample(&r, "E_balance", k), 0.);
        old = v;
        time = t;
    }
    assert!(sum_d > 0. && sum_n > 0.);
    assert_eq!(r.audit_csv().lines().count(), 45);
}

#[test]
fn capacitor_authored_polarity_is_not_the_diode_polarity() {
    let forward = run(DECK);
    let flipped = run(&DECK.replace("capacitor Cap A B", "capacitor Cap B A"));
    for (i, _) in forward.waves.time().iter().enumerate() {
        near(sample(&forward, "Vc", i), -sample(&flipped, "Vc", i));
        near(sample(&forward, "Ic", i), -sample(&flipped, "Ic", i));
        for name in ["Vd", "Id", "E_diode", "E_resistor", "E_capacitor"] {
            near(sample(&forward, name, i), sample(&flipped, name, i));
        }
    }
}

#[test]
fn domain_exclusion_budget_and_unrepresentable_initial_hold_are_separate() {
    let hard_drive = DECK
        .replace("P GND 2 V", "P GND 24 V")
        .replace("2.5e-10 A .025 V", "1e-18 A .005 V");
    assert_eq!(
        error(&hard_drive),
        "P_STAMP_DIODE_DOMAIN D step 1: no root in the supported inclusive Shockley envelope"
    );
    let low_budget = DECK.replace(".025 V\n", ".025 V max-iterations 1\n");
    assert_eq!(
        error(&low_budget),
        "P_STAMP_DIODE_CONVERGENCE D step 1: exhausted 1 Newton updates"
    );
    let tiny_hold = DECK
        .replace("P GND 2 V", "P GND 16 V")
        .replace("N GND 1 V", "N GND 16 V")
        .replace(".03125 F 0 V", ".03125 F 8.673617379884035e-19 V")
        .replace("time .125 s .34375 s", "time .125 s 0 s");
    assert_eq!(
        error(&tiny_hold),
        "P_STAMP_DIODE_RESIDUAL D t0: authored nonzero capacitor voltage cannot be certified at the raw terminals"
    );
}

#[test]
fn controlled_diode_mixture_is_still_the_old_named_refusal() {
    let old = format!("{DECK}voltage-controlled-current Pump A B A B 0.125 S\n");
    assert_eq!(
        error(&old),
        "P_STAMP_TOPOLOGY D: residual BE admits only fixed resistors, independent DC voltages, capacitor/inductor branches and VCCS"
    );
}
