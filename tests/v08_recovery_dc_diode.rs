use ruat::physics::{Physics, PhysicsRun};

const CIRCUIT: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node N
voltage Supply S G 5 V
resistor R S N 1000 ohm
diode D N G 1e-12 A 0.026 V
";
const HEADER: &str = "time_s,P_source_delivered_W,P_resistor_W,P_diode_W,P_balance_W,E_source_delivered_J,E_resistor_J,E_diode_J,E_balance_J";

fn run(s: &str) -> PhysicsRun {
    Physics::parse(s).unwrap().simulate().unwrap()
}
fn error(s: &str) -> String {
    Physics::parse(s).and_then(|p| p.simulate()).unwrap_err()
}

fn reading(r: &PhysicsRun, label: &str) -> [f64; 3] {
    let row = r
        .audit_csv()
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .find(|p| p[1] == "branch" && p[2] == label)
        .unwrap();
    row[5..8]
        .iter()
        .map(|p| p.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
fn near(a: f64, b: f64, limit: f64) {
    assert!((a - b).abs() <= limit, "{a:.16e} vs {b:.16e}, {limit:.2e}");
}

// Independent series equation, deliberately bisection rather than Newton.
fn series_bias(source: f64, r: f64, isat: f64, scale: f64, mut lo: f64, mut hi: f64) -> f64 {
    for _ in 0..80 {
        let v = 0.5 * (lo + hi);
        if (source - v) / r > isat * (v / scale).exp_m1() {
            lo = v;
        } else {
            hi = v;
        }
    }
    0.5 * (lo + hi)
}
fn diagnostic_count(r: &PhysicsRun, key: &str) -> usize {
    let mark = format!(r#""{key}":"#);
    r.json()
        .split_once(&mark)
        .unwrap()
        .1
        .split([',', '}'])
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn forward_uses_real_shockley_bias_and_separate_dissipation_on_the_full_time_grid() {
    let r = run(CIRCUIT);
    assert_eq!(r.waves.csv().lines().next(), Some(HEADER));
    assert_eq!(r.waves.time().len(), 5);
    assert_eq!(r.waves.time().last().copied(), Some(0.325));
    assert!(r.json().contains(r#""variant":"nonlinear_diode_dc""#));
    assert!(
        r.json()
            .contains(r#""D":{"kind":"shockley","from":"N","to":"G""#)
    );
    assert!(r.json().contains(r#""kind":"damped_newton_load_line""#));
    let v = series_bias(5., 1000., 1e-12, 0.026, 0., 0.9);
    let i = (5. - v) / 1000.;
    let [actual_v, actual_i, actual_p] = reading(&r, "D");
    near(actual_v, v, 5e-12);
    near(actual_i, i, 5e-12);
    near(actual_p, v * i, 5e-12);
    for (k, &t) in r.waves.time().iter().enumerate() {
        near(
            r.waves.signal("E_resistor").unwrap().values()[k],
            1000. * i * i * t,
            1e-11,
        );
        near(
            r.waves.signal("E_diode").unwrap().values()[k],
            v * i * t,
            1e-11,
        );
        near(r.waves.signal("E_balance").unwrap().values()[k], 0., 1e-11);
    }
    let p = run(&CIRCUIT.replace("1e-12 A 0.026 V", "1 pA 26 mV"));
    near(reading(&p, "D")[0], actual_v, 5e-12);
}

#[test]
fn small_thermal_scale_uses_a_true_bounded_newton_search_not_exp_of_open_circuit() {
    let src = CIRCUIT
        .replace("1000 ohm", "100 ohm")
        .replace("0.026 V", "0.005 V");
    let r = run(&src);
    let v = series_bias(5., 100., 1e-12, 0.005, 0., 0.2);
    let d = reading(&r, "D");
    near(d[0], v, 5e-12);
    near(d[1], (5. - v) / 100., 5e-12);
    assert!(diagnostic_count(&r, "iterations") > 0);
    assert!(diagnostic_count(&r, "backtracks") > 0);
    assert!(diagnostic_count(&r, "trial_evaluations") > diagnostic_count(&r, "iterations"));
}

#[test]
fn reverse_and_weak_forward_values_preserve_polarity_and_energy() {
    let r = run(&CIRCUIT.replace("5 V", "-4 V").replace("1e-12 A", "1e-9 A"));
    let [v, i, p] = reading(&r, "D");
    assert!(v < 0. && i < 0. && p > 0.);
    near(i, -1e-9, 1e-18);
    let tiny = run(&CIRCUIT
        .replace("5 V", "1e-6 V")
        .replace("1000 ohm", "100 ohm")
        .replace("1e-12 A 0.026 V", "1e-5 A 0.05 V"));
    let expected = (1e-6 - series_bias(1e-6, 100., 1e-5, 0.05, 0., 1e-6)) / 100.;
    let i = reading(&tiny, "D")[1];
    assert!(i > 0.);
    near(i, expected, 2e-17);
    let zero = run(&CIRCUIT.replace("5 V", "0 V").replace("0.325 s", "0 s"));
    assert_eq!(zero.waves.time(), &[0.]);
    assert_eq!(reading(&zero, "D"), [0., 0., 0.]);
    assert_eq!(diagnostic_count(&zero, "iterations"), 0);
}

#[test]
fn published_branch_voltage_and_decimal_node_difference_meet_the_original_load_line() {
    const BRIDGE: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node A
node B
voltage Supply S G 9 V
resistor AA S A 2000 ohm
resistor AB A G 1000 ohm
resistor BA S B 1000 ohm
resistor BB B G 2000 ohm
resistor Shunt A B 3000 ohm
diode D B A 1e-9 A 0.026 V
";
    // Subtract the authored decimal *output* strings as integers before
    // converting the difference. This is independent of binary64 node
    // subtraction and catches common-mode truncation in the public wire.
    fn decimal(s: &str) -> (i128, i32) {
        let (mantissa, exponent) = s.split_once('e').unwrap();
        let (whole, fraction) = mantissa.split_once('.').unwrap();
        assert_eq!(fraction.len(), 24);
        (
            format!("{whole}{fraction}").parse().unwrap(),
            exponent.parse::<i32>().unwrap() - 24,
        )
    }
    fn decimal_difference(a: &str, b: &str) -> f64 {
        let (ai, ae) = decimal(a);
        let (bi, be) = decimal(b);
        let exp = ae.min(be);
        let a = ai * 10_i128.pow(u32::try_from(ae - exp).unwrap());
        let b = bi * 10_i128.pow(u32::try_from(be - exp).unwrap());
        format!("{}e{exp}", a - b).parse().unwrap()
    }
    fn field(json: &str, key: &str) -> f64 {
        let mark = format!("\"{key}\":");
        json.split_once(&mark)
            .unwrap()
            .1
            .split([',', '}'])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    }
    let stress = CIRCUIT
        .replace("1000 ohm", "100 ohm")
        .replace("0.026 V", "0.005 V");
    // The bridge Thevenin voltage and resistance follow from the two
    // loaded divider equations and the Norton unit-port response.
    for (deck, terminals, authored) in [
        (CIRCUIT, ["N", "G"], [5_f64, 1000., 1e-12, 0.026]),
        (&stress, ["N", "G"], [5_f64, 100., 1e-12, 0.005]),
        (BRIDGE, ["B", "A"], [27. / 13., 12000. / 13., 1e-9, 0.026]),
    ] {
        let out = run(deck);
        let terminals = terminals.map(|name| {
            out.audit_csv()
                .lines()
                .find_map(|row| {
                    let f = row.split(',').collect::<Vec<_>>();
                    (f[1] == "node" && f[2] == name).then_some(f[5])
                })
                .unwrap()
        });
        let decimal_v = decimal_difference(terminals[0], terminals[1]);
        let binary_v = terminals[0].parse::<f64>().unwrap() - terminals[1].parse::<f64>().unwrap();
        let [v, current, _] = reading(&out, "D");
        assert_eq!(v.to_bits(), binary_v.to_bits());
        let [voc, rth, isat, nvt] = authored;
        for v in [decimal_v, binary_v] {
            let ri = rth * (isat * (v / nvt).exp_m1());
            let f = v - voc + ri;
            let limit = 2e-15 + 32. * f64::EPSILON * (v.abs() + voc.abs() + ri.abs());
            assert!(
                f.abs() <= limit,
                "uncertified public terminal drop: {f:e}, bound {limit:e}"
            );
        }
        assert_eq!(
            current.to_bits(),
            (isat * (binary_v / nvt).exp_m1()).to_bits()
        );
        let nodes = out
            .json()
            .split_once("\"final_voltages_v\":{")
            .unwrap()
            .1
            .split_once('}')
            .unwrap()
            .0;
        let [from, to] = if deck == BRIDGE {
            ["B", "A"]
        } else {
            ["N", "G"]
        };
        for (name, text) in [from, to].into_iter().zip(terminals) {
            assert!(
                nodes
                    .split(',')
                    .any(|node| node == format!("\"{name}\":{text}"))
            );
        }
        let measured_voc = field(out.json(), "open_circuit_voltage_v");
        let measured_rth = field(out.json(), "port_resistance_ohm");
        let ri = measured_rth * current;
        let actual = (binary_v - measured_voc + ri).abs();
        let limit = 2e-15 + 32. * f64::EPSILON * (binary_v.abs() + measured_voc.abs() + ri.abs());
        assert_eq!(
            field(out.json(), "final_abs_residual_v").to_bits(),
            actual.to_bits()
        );
        assert_eq!(
            field(out.json(), "residual_limit_v").to_bits(),
            limit.to_bits()
        );
    }
}

#[test]
fn topology_bias_domain_and_real_newton_budget_failure_have_distinct_diagnostics() {
    for (s, code) in [
        (
            CIRCUIT.replace("0.026 V", "0.026 V max-iterations 1"),
            "P_DIODE_CONVERGENCE D: exhausted 1",
        ),
        (
            CIRCUIT.replace("0.026 V", "0.026 V max-iterations 01"),
            "P_DIODE_RANGE D",
        ),
        (
            CIRCUIT.replace("0.026 V", "0.026 V max-iterations"),
            "P_SYNTAX",
        ),
        (CIRCUIT.replace("1e-12 A", "1e-12 A*s/s"), "P_UNIT D"),
        (CIRCUIT.replace("1e-12 A", "1e-333 A"), "P_NUMERIC"),
        (CIRCUIT.replace("0.026 V", "0.001 V"), "P_DIODE_RANGE D"),
        (CIRCUIT.replace("5 V", "-6 V"), "P_DIODE_DOMAIN D"),
        (
            CIRCUIT
                .replace("5 V", "24 V")
                .replace("1000 ohm", "1 ohm")
                .replace("1e-12 A 0.026 V", "1e-18 A 0.005 V"),
            "P_DIODE_DOMAIN D",
        ),
        (
            CIRCUIT.replace("diode D N G", "diode D S G"),
            "P_DIODE_CONSTRAINT D",
        ),
        (
            format!("{CIRCUIT}voltage Duplicate S G 5 V\n"),
            "P_DIODE_RANK",
        ),
        (format!("{CIRCUIT}node Other\n"), "P_FLOATING"),
        (
            format!("{CIRCUIT}voltage-controlled-current Ctrl N G S G 0.001 S\n"),
            "P_DIODE_TOPOLOGY Ctrl: diode DC does not admit controlled sources",
        ),
        (
            format!("{CIRCUIT}voltage-sensor Observe N G\n"),
            "P_DIODE_TOPOLOGY Observe: diode DC does not admit sensors",
        ),
        (
            format!("{CIRCUIT}switch Open S N open\n"),
            "P_DIODE_TOPOLOGY Open: diode DC does not admit switches",
        ),
        (
            format!(
                "{CIRCUIT}switch A S N open\nvoltage-sensor AProbe N G\nvoltage-controlled-current ZCtrl N G S G 0.001 S\nvoltage-controlled-voltage BCtrl N G S G 1 1\n"
            ),
            "P_DIODE_TOPOLOGY BCtrl: diode DC does not admit controlled sources",
        ),
        (format!("{CIRCUIT}diode E N G 1 pA 0.026 V\n"), "P_LIMIT"),
    ] {
        let actual = error(&s);
        assert!(actual.contains(code), "{actual:?} vs {code}");
    }
}
