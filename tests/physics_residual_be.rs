use ruat::physics::{Physics, PhysicsRun};

const RC: &str = "ruat-physics 1
analysis residual-be
time 0.1 s 0.325 s
ground G
node S
node X
node Y
voltage Drive S G 1 V
resistor Feed S X 1 ohm
resistor Link X Y 1 ohm
resistor Sink Y G 1 ohm
capacitor Cap X G 1 F 0 V
voltage-controlled-current Gm Y G X G 0.5 S
";

const RLC: &str = "ruat-physics 1
analysis residual-be
time 0.1 s 0.325 s
ground G
node S
node X
node Y
voltage Drive S G 5 V
resistor Feed S X 2 ohm
resistor Return Y G 4 ohm
capacitor Cap X G 0.5 F 1 V
inductor Coil X Y 0.25 H -0.5 A
voltage-controlled-current Gm G Y X Y 125 mS
";

fn run(deck: &str) -> PhysicsRun {
    Physics::parse(deck).unwrap().simulate().unwrap()
}

fn refusal(deck: &str) -> String {
    Physics::parse(deck).and_then(|x| x.simulate()).unwrap_err()
}

fn near(a: f64, b: f64) {
    assert!(
        (a - b).abs() <= 2e-12 + 2e-12 * b.abs(),
        "{a:.17e} versus {b:.17e}"
    );
}

fn value(run: &PhysicsRun, k: usize, channel: &str) -> f64 {
    run.waves.signal(channel).unwrap().values()[k]
}

fn branch(out: &PhysicsRun, label: &str) -> Vec<[f64; 4]> {
    out.audit_csv()
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cells = line.split(',').collect::<Vec<_>>();
            (cells[1] == "branch" && cells[2] == label)
                .then(|| [cells[0], cells[5], cells[6], cells[7]].map(|s| s.parse().unwrap()))
        })
        .collect()
}

#[test]
fn one_solved_stamp_path_drives_remote_rc_and_signed_energy() {
    let out = run(RC);
    assert!(
        out.json()
            .contains(r#""variant":"mixed_residual_be","status":"unchecked","samples":5"#)
    );
    assert!(
        out.json()
            .contains(r#""kind":"terminal_residual_be","dae_index":1"#)
    );
    assert!(out.json().contains(r#""inductor":null"#));
    let gm = branch(&out, "Gm");
    let drive = branch(&out, "Drive");
    assert_eq!(
        out.waves.time(),
        &[0., 0.1, 0.2, 0.30000000000000004, 0.325]
    );
    let mut x = 0.;
    let mut fixed = 0.;
    let mut ctrl = 0.;
    let mut heat = 0.;
    let mut be_loss = 0.;
    let mut previous_t = 0.;
    for (k, &t) in out.waves.time().iter().enumerate() {
        let h = t - previous_t;
        let old = x;
        // Independent reduced backward Euler x' + 7 x/4 = 1, y=x/4.
        x = (x + h) / (1. + 1.75 * h);
        let y = x / 4.;
        let ic = 1. - 1.75 * x;
        fixed += h * (1. - x);
        ctrl -= h * y * (0.5 * x);
        heat += h * ((1. - x) * (1. - x) + (x - y) * (x - y) + y * y);
        be_loss += 0.5 * (x - old) * (x - old);
        near(value(&out, k, "Vc"), x);
        near(value(&out, k, "Ic"), ic);
        near(value(&out, k, "IL"), 0.);
        near(value(&out, k, "VL"), 0.);
        near(value(&out, k, "step"), h);
        near(gm[k][0], t);
        near(gm[k][1], y);
        near(gm[k][2], 0.5 * x);
        near(gm[k][3], y * 0.5 * x);
        near(drive[k][3], -(1. - x));
        near(value(&out, k, "E_source_delivered"), fixed);
        near(value(&out, k, "E_controlled_delivered"), ctrl);
        near(value(&out, k, "E_resistor"), heat);
        near(value(&out, k, "E_BE_numerical_dissipation"), be_loss);
        near(value(&out, k, "E_balance"), 0.);
        previous_t = t;
    }
    assert!(value(&out, 4, "E_controlled_delivered") < 0.);
    assert!(value(&out, 4, "E_BE_numerical_dissipation") > 0.);
}

#[test]
fn mixed_rlc_uses_same_matrix_with_nonzero_authored_storage_and_partial_end() {
    let out = run(RLC);
    let gm = branch(&out, "Gm");
    let mut v = 1.;
    let mut i = -0.5;
    let mut t0 = 0.;
    assert!(out.json().contains(r#""initial_current_a":-0.5"#));
    for (k, &t) in out.waves.time().iter().enumerate() {
        let h = t - t0;
        // Independent nodal elimination: y=(v+8i)/3, v'=5-v-2i,
        // i'=8v/3-32i/3. The coupled two-state BE update follows directly.
        let (a, b, c, d) = (1. + h, 2. * h, -8. * h / 3., 1. + 32. * h / 3.);
        let (rhs0, rhs1) = (v + 5. * h, i);
        let det = a * d - b * c;
        v = (d * rhs0 - b * rhs1) / det;
        i = (a * rhs1 - c * rhs0) / det;
        let y = (v + 8. * i) / 3.;
        near(value(&out, k, "Vc"), v);
        near(value(&out, k, "IL"), i);
        near(value(&out, k, "Ic"), (5. - v) / 2. - i);
        near(value(&out, k, "VL"), v - y);
        near(gm[k][1], -y);
        near(gm[k][2], (v - y) / 8.);
        near(value(&out, k, "E_balance"), 0.);
        t0 = t;
    }
    assert!(gm[0][3] > 0.);
}

#[test]
fn parallel_accumulation_and_authored_order_are_deterministic() {
    let parallel = RC.replace(
        "resistor Link X Y 1 ohm",
        "resistor LinkA X Y 2 ohm\nresistor LinkB X Y 2 ohm",
    );
    let a = run(&parallel);
    let b = run(RC);
    for (i, _) in a.waves.time().iter().enumerate() {
        near(value(&a, i, "Vc"), value(&b, i, "Vc"));
        near(value(&a, i, "E_resistor"), value(&b, i, "E_resistor"));
    }
    let mut lines = parallel.lines().collect::<Vec<_>>();
    lines[2..].reverse();
    let reversed = run(&lines.join("\n"));
    assert_eq!(a.waves.csv(), reversed.waves.csv());
    assert_eq!(a.audit_csv(), reversed.audit_csv());
    assert_eq!(a.json(), reversed.json());
}

#[test]
fn grounded_dependent_rows_fail_at_actual_initial_or_first_step_rank() {
    let negative = RC.replace("resistor Link X Y 1 ohm\n", "").replace(
        "voltage-controlled-current Gm Y G X G 0.5 S",
        "voltage-controlled-current Gm Y G Y G -1 S",
    );
    assert_eq!(
        refusal(&negative),
        "P_STAMP_RANK t0: terminal residual Jacobian is singular or ill-conditioned"
    );
    let singular = RC
        .replace("time 0.1 s 0.325 s", "time 0.25 s 0.25 s")
        .replace(
            "voltage-controlled-current Gm Y G X G 0.5 S",
            "voltage-controlled-current Gm X G X G -5 S",
        )
        .replace("resistor Link X Y 1 ohm\n", "");
    for deck in [singular.clone(), singular.replace("S G 1 V", "S G 0 V")] {
        assert_eq!(
            refusal(&deck),
            "P_STAMP_RANK step 1: terminal residual Jacobian is singular or ill-conditioned"
        );
    }
}

#[test]
fn only_exact_new_first_opt_in_admits_mixed_components() {
    let legacy = RC.replace("analysis residual-be\n", "");
    assert!(refusal(&legacy).contains("P_CONTROL_TOPOLOGY Cap"));
    let late = RC.replace("analysis residual-be\n", "") + "analysis residual-be\n";
    assert!(refusal(&late).starts_with("line 13: P_SYNTAX"));
    let wrong = RC.replace(
        "voltage-controlled-current Gm Y G X G 0.5 S",
        "voltage-controlled-voltage Other Y G X G 0.5 1",
    );
    assert_eq!(
        refusal(&wrong),
        "P_STAMP_TOPOLOGY Other: residual BE admits only fixed resistors, independent DC voltages, capacitor/inductor branches and VCCS"
    );
    let clamp = RC.to_owned() + "voltage Clamp X G 0 V\n";
    assert_eq!(
        refusal(&clamp),
        "P_STAMP_CONSTRAINT Cap: initial capacitor voltage is fixed by an ideal source path"
    );
    assert_eq!(
        refusal(&clamp.replace("1 F 0 V", "1 F 1 V")),
        "P_STAMP_INITIAL Cap: authored capacitor voltage conflicts with the fixed source path"
    );
}

#[test]
fn shared_assembly_keeps_legacy_rl_without_c_on_its_own_grid_and_ledger() {
    let deck = "ruat-physics 1
analysis dae-be
time 0.5 s 1.25 s
ground G
node S
node X
voltage Drive S G 3 V
resistor Feed S X 2 ohm
inductor Coil X G 1 H -0.75 A
";
    let out = run(deck);
    assert!(out.json().contains(r#""variant":"dae_backward_euler""#));
    assert!(out.json().contains(r#""capacitor":null"#));
    assert!(!out.waves.csv().contains("E_controlled_delivered"));
    assert_eq!(out.waves.time(), &[0., 0.5, 1., 1.25]);
    let mut current = -0.75;
    let mut source = 0.;
    let mut heat = 0.;
    let mut loss = 0.;
    for (k, h) in [0., 0.5, 0.5, 0.25].into_iter().enumerate() {
        let prior = current;
        current = (prior + 3. * h) / (1. + 2. * h);
        source += 3. * h * current;
        heat += 2. * h * current * current;
        loss += 0.5 * (current - prior) * (current - prior);
        near(value(&out, k, "step"), h);
        near(value(&out, k, "IL"), current);
        near(value(&out, k, "VL"), 3. - 2. * current);
        near(value(&out, k, "E_source_delivered"), source);
        near(value(&out, k, "E_resistor"), heat);
        near(value(&out, k, "E_BE_numerical_dissipation"), loss);
    }
}

#[test]
fn shared_assembly_preserves_legacy_conductance_and_accumulation_precedence() {
    let deck = "ruat-physics 1
analysis dae-be
time 0.125 s 0 s
ground G
node X
resistor First X G 1e-308 ohm
resistor Second X G 1e-308 ohm
resistor Tail X G 1e-320 ohm
capacitor Store X G 1 F 0 V
";
    assert_eq!(refusal(deck), "P_NUMERIC non-finite DAE MNA coefficient");
    let first_conductance = deck.replace("resistor Second X G 1e-308 ohm\n", "");
    assert_eq!(
        refusal(&first_conductance),
        "P_NUMERIC non-finite DAE resistor conductance"
    );
}
