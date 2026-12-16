use ruat::physics::{Physics, PhysicsRun};

const DELIVER: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node O
voltage Drive S G 5 V
resistor Input S G 5 ohm
resistor Load O G 20 ohm
voltage-controlled-voltage E O G S G -2 1
";

const ABSORB: &str = "ruat-physics 1
time 0.1 s 0.325 s
ground G
node S
node O
voltage Drive S G 10 V
resistor Feed S O 2 ohm
resistor Load O G 8 ohm
voltage-controlled-current Read O G S G 100 mS
";

const HEADER: &str = "time_s,P_source_delivered_W,P_resistor_W,P_balance_W,E_source_delivered_J,E_resistor_J,E_balance_J";

fn run(source: &str) -> PhysicsRun {
    Physics::parse(source).unwrap().simulate().unwrap()
}

fn err(source: &str) -> String {
    Physics::parse(source)
        .and_then(|p| p.simulate())
        .unwrap_err()
}

fn check(a: f64, b: f64) {
    assert!((a - b).abs() <= 2e-12, "{a:.16e} vs {b:.16e}");
}

fn channel<'a>(r: &'a PhysicsRun, n: &str) -> &'a [f64] {
    r.waves.signal(n).unwrap().values()
}

fn first_branch(r: &PhysicsRun, label: &str) -> [f64; 3] {
    let row = r
        .audit_csv()
        .lines()
        .skip(1)
        .find(|line| line.split(',').nth(2) == Some(label))
        .unwrap();
    let v = row
        .split(',')
        .skip(5)
        .map(|s| s.parse().unwrap())
        .collect::<Vec<_>>();
    v.try_into().unwrap()
}

#[test]
fn vcvs_debits_signed_source_energy_without_loading_control_nodes() {
    let r = run(DELIVER);
    let csv = r.waves.csv();
    let mut rows = csv.lines();
    assert_eq!(rows.next(), Some(HEADER));
    let columns = rows.next().unwrap().split(',').collect::<Vec<_>>();
    for (key, csv_power) in ["source_delivered_power_w", "resistor_power_w"]
        .into_iter()
        .zip(&columns[1..3])
    {
        let marker = format!(r#""{key}":"#);
        let json_power = r
            .json()
            .split_once(&marker)
            .unwrap()
            .1
            .split([',', '}'])
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert_eq!(
            json_power.to_bits(),
            csv_power.parse::<f64>().unwrap().to_bits()
        );
    }
    assert_eq!(r.waves.time().last().copied(), Some(0.325));
    assert_eq!(r.waves.time().len(), 5);
    assert!(
        r.json()
            .contains(r#""variant":"controlled_dc","status":"unchecked""#)
    );
    assert!(r.json().contains(
        r#""E":{"kind":"vcvs","control_from":"S","control_to":"G","gain":-2,"gain_unit":"1"}"#
    ));
    for (observed, expected) in first_branch(&r, "E").into_iter().zip([-10., 0.5, -5.]) {
        check(observed, expected);
    }
    for (observed, expected) in first_branch(&r, "Drive").into_iter().zip([5., -1., -5.]) {
        check(observed, expected);
    }
    for (i, &t) in r.waves.time().iter().enumerate() {
        check(channel(&r, "P_source_delivered")[i], 10.);
        check(channel(&r, "P_resistor")[i], 10.);
        check(channel(&r, "P_balance")[i], 0.);
        check(channel(&r, "E_source_delivered")[i], 10. * t);
        check(channel(&r, "E_resistor")[i], 10. * t);
        check(channel(&r, "E_balance")[i], 0.);
    }
}

#[test]
fn vccs_absorbs_power_and_reversing_both_orientation_and_gain_keeps_the_network() {
    let r = run(ABSORB);
    let reversed = run(&ABSORB.replace("Read O G S G 100 mS", "Read G O S G -0.1 S"));
    for (observed, expected) in first_branch(&r, "Read").into_iter().zip([6.4, 1., 6.4]) {
        check(observed, expected);
    }
    for (observed, expected) in first_branch(&reversed, "Read")
        .into_iter()
        .zip([-6.4, -1., 6.4])
    {
        check(observed, expected);
    }
    assert!(r.json().contains(
        r#""kind":"vccs","control_from":"S","control_to":"G","gain":0.1,"gain_unit":"S""#
    ));
    for (i, &t) in r.waves.time().iter().enumerate() {
        check(channel(&r, "P_source_delivered")[i], 11.6);
        check(channel(&r, "P_resistor")[i], 11.6);
        check(channel(&reversed, "E_source_delivered")[i], 11.6 * t);
    }
    let zero = run(&ABSORB.replace("0.325 s", "0 s"));
    assert_eq!(zero.waves.time(), &[0.]);
    check(channel(&zero, "E_source_delivered")[0], 0.);
}

#[test]
fn voltage_constraint_rank_and_nonanchoring_terms_are_rejected_deterministically() {
    for (gain, state) in [(-2, "non-unique"), (-3, "inconsistent")] {
        let input = format!("{DELIVER}voltage-controlled-voltage Second O G S G {gain} 1\n");
        let error = err(&input);
        assert!(
            error.starts_with("P_CONTROL_RANK") && error.contains(state),
            "{error}"
        );
        assert!(
            error.contains("active branches: Drive, E, Second"),
            "{error}"
        );
    }
    let cancels = ABSORB.replace("Read O G S G 100 mS", "Read O G O G -0.625 S");
    let error = err(&cancels);
    assert!(
        error.starts_with("P_CONTROL_RANK") && error.contains("inconsistent"),
        "{error}"
    );
    for (src, code) in [
        (DELIVER.replace(" -2 1", " -2 V/V"), "P_UNIT"),
        (ABSORB.replace("100 mS", "0.1 S*s/s"), "P_UNIT"),
        (ABSORB.replace("100 mS", "1e-333 S"), "P_NUMERIC"),
        (
            DELIVER.replace("E O G S G -2 1", "E O G S S -2 1"),
            "P_PORT",
        ),
        (
            DELIVER.replace("E O G S G -2 1", "E O G Other G -2 1"),
            "P_PORT",
        ),
        (
            DELIVER.replace("voltage-controlled-voltage", "current-controlled-voltage"),
            "P_SYNTAX",
        ),
        (
            format!("{DELIVER}capacitor Test O G 1e-6 F 0 V\n"),
            "P_CONTROL_TOPOLOGY",
        ),
        (
            format!("{ABSORB}node U\nvoltage-controlled-current Other U G S G 0 S\n"),
            "P_FLOATING",
        ),
        (
            format!("{DELIVER}node U\nvoltage-controlled-voltage Extra S G U G 0 1\n"),
            "P_FLOATING",
        ),
        (format!("{DELIVER}resistor E O G 10 ohm\n"), "P_ID"),
    ] {
        let problem = err(&src);
        assert!(problem.contains(code), "{problem} vs {code}");
    }
}

#[test]
fn the_homogeneous_resistive_network_has_no_hidden_source_or_storage() {
    let r = run(&ABSORB
        .replace("voltage Drive S G 10 V\n", "")
        .replace("100 mS", "0 S"));
    for name in [
        "P_source_delivered",
        "P_resistor",
        "E_source_delivered",
        "E_resistor",
    ] {
        assert!(channel(&r, name).iter().all(|&x| x == 0.));
    }
    assert!(r.json().contains(r#""capacitor":null,"inductor":null"#));
}
