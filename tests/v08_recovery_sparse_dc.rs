use ruat::physics::{PHYSICS_LIMIT, Physics, PhysicsRun};
use std::fmt::Write as _;

const PASSIVE: &str = "ruat-physics 1
# Only the first noncomment statement can opt in.
analysis sparse-dc
time 0.1 s 0.325 s
ground G
node S
node A
node B
voltage Drive S G 12 V
voltage Step A B 2 V
resistor Feed S A 6 ohm
resistor Inside A B 2 ohm
resistor Tail B G 3 ohm
resistor Parallel B G 6 ohm
";

fn run(text: &str) -> PhysicsRun {
    Physics::parse(text).unwrap().simulate().unwrap()
}

fn refusal(text: &str) -> String {
    Physics::parse(text).and_then(|p| p.simulate()).unwrap_err()
}

fn reading(run: &PhysicsRun, tag: &str) -> [f64; 3] {
    let first = run
        .audit_csv()
        .lines()
        .skip(1)
        .map(|s| s.split(',').collect::<Vec<_>>())
        .find(|f| f[0] == "0" && f[1] == "branch" && f[2] == tag)
        .unwrap();
    [first[5], first[6], first[7]].map(|x| x.parse().unwrap())
}

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 4e-11,
        "{actual:.16e} vs {expected:.16e}"
    );
}

fn oriented(actual: [f64; 3], expected: [f64; 3]) {
    for (a, b) in actual.into_iter().zip(expected) {
        near(a, b);
    }
}

#[test]
fn affine_drop_internal_resistor_parallel_stamps_and_recovered_source_work() {
    let out = run(PASSIVE);
    // A = B + 2, (A−12)/6 + B/3 + B/6 = 0. The resistor within
    // A/B cancels in the quotient, but not the measured Step branch current.
    oriented(reading(&out, "Drive"), [12., -1.25, -15.]);
    oriented(reading(&out, "Step"), [2., 0.25, 0.5]);
    oriented(reading(&out, "Inside"), [2., 1., 2.]);
    oriented(reading(&out, "Parallel"), [2.5, 2.5 / 6., 6.25 / 6.]);
    assert!(
        out.json()
            .contains(r#""variant":"sparse_dc","status":"unchecked","samples":5"#)
    );
    assert!(out.json().contains(r#""physical_nodes":4,"resistors":4,"ideal_voltage_sources":2,"affine_groups":2,"quotient_unknowns":1,"triplet_count":3,"csr_nnz":1"#));
    assert_eq!(out.waves.time().last().copied(), Some(0.325));
    near(
        *out.waves
            .signal("E_resistor")
            .unwrap()
            .values()
            .last()
            .unwrap(),
        14.5 * 0.325,
    );
    let reversed = run(&PASSIVE.replace("Step A B 2 V", "Step B A -2 V"));
    oriented(reading(&reversed, "Step"), [-2., -0.25, 0.5]);
    oriented(reading(&reversed, "Drive"), reading(&out, "Drive"));
}

#[test]
fn empty_quotient_really_skips_cg_but_still_solves_currents() {
    let out = run("ruat-physics 1
analysis sparse-dc
time 1 s 0 s
ground G
node A
node B
voltage Drive A G 12 V
voltage Offset B A -9 V
resistor Heat A B 3 ohm
");
    oriented(reading(&out, "Drive"), [12., 0., 0.]);
    oriented(reading(&out, "Offset"), [-9., 3., -27.]);
    oriented(reading(&out, "Heat"), [9., 3., 27.]);
    assert!(
        out.json()
            .contains(r#""quotient_unknowns":0,"triplet_count":0,"csr_nnz":0"#)
    );
    assert!(out.json().contains(r#""csr_storage_bytes":0,"dense_f64_payload_bytes":0,"cg_invoked":false,"iterations":0,"max_iterations":0,"relative_residual":0"#));
    assert_eq!(out.waves.time(), [0.]);
}

#[test]
fn grounded_homogeneous_system_is_not_confused_with_empty_quotient() {
    let out = run("ruat-physics 1
analysis sparse-dc
time 1 s 1.5 s
ground G
node A
node B
resistor RA A G 2 ohm
resistor RB A B 3 ohm
");
    assert!(
        out.json()
            .contains(r#""quotient_unknowns":2,"triplet_count":5,"csr_nnz":4"#)
    );
    assert!(out.json().contains(r#""cg_invoked":true,"iterations":0"#));
    assert_eq!(reading(&out, "RB"), [0., 0., 0.]);
    assert_eq!(out.waves.time(), [0., 1., 1.5]);
}

#[test]
fn ideal_source_forest_lifts_a_truly_meshed_resistor_quotient() {
    let mut text =
        String::from("ruat-physics 1\nanalysis sparse-dc\ntime 0.25 s 0.25 s\nground G\n");
    for row in 0..7 {
        for col in 0..7 {
            writeln!(text, "node N{row}{col}").unwrap();
            if col < 6 {
                writeln!(
                    text,
                    "resistor H{row}{col} N{row}{col} N{row}{} 1 ohm",
                    col + 1
                )
                .unwrap();
            }
            if row < 6 {
                writeln!(
                    text,
                    "resistor V{row}{col} N{row}{col} N{}{col} 2 ohm",
                    row + 1
                )
                .unwrap();
            }
        }
    }
    for row in 0..6 {
        writeln!(text, "voltage L{row} N{row}0 N{}0 0 V", row + 1).unwrap();
        writeln!(text, "voltage R{row} N{row}6 N{}6 0 V", row + 1).unwrap();
    }
    text.push_str("voltage Left N00 G 0 V\nvoltage Right N06 G 6 V\n");
    let out = run(&text);
    assert!(
        out.json()
            .contains(r#""quotient_unknowns":35,"triplet_count":246,"csr_nnz":151"#)
    );
    oriented(reading(&out, "H34"), [-1., -1., 1.]);
    oriented(reading(&out, "V34"), [0., 0., 0.]);
    oriented(reading(&out, "Left"), [0., 7., 0.]);
    oriented(reading(&out, "Right"), [6., -7., -42.]);
    oriented(reading(&out, "R2"), [0., 4., 0.]);
    oriented(reading(&out, "L2"), [0., -4., 0.]);
    near(out.waves.signal("E_resistor").unwrap().values()[1], 10.5);
}

#[test]
fn rank_floating_and_unrepresentable_original_drop_are_distinct() {
    let cycle = format!("{PASSIVE}voltage ZLoop B S -9.5 V\nvoltage YClamp A G 4.5 V\n");
    assert_eq!(
        refusal(&cycle),
        "P_SPARSE_DC_RANK ZLoop: compatible but non-unique ideal voltage-source cycle"
    );
    assert_eq!(
        refusal(&cycle.replace("-9.5 V", "-9 V")),
        "P_SPARSE_DC_RANK ZLoop: inconsistent ideal voltage-source cycle"
    );
    assert_eq!(
        refusal(&format!("{PASSIVE}node X\nnode Y\nvoltage Wire X Y 0 V\n")),
        "P_FLOATING no positive-resistor path to reference G: X, Y"
    );
    let common = "ruat-physics 1
analysis sparse-dc
time 1 s 0 s
ground GND
node SUP
node A
node B
voltage Drive SUP GND 36028797018963968 V
resistor Feed SUP A 1 ohm
voltage Step A B 1 V
resistor Return B GND 1 ohm
";
    assert_eq!(
        refusal(common),
        "P_SPARSE_DC_NUMERIC Step: original fixed voltage cannot be certified from raw terminals"
    );
}

#[test]
fn mode_marker_and_budgets_do_not_expand_the_legacy_parser() {
    let without = PASSIVE.replace("analysis sparse-dc\n", "");
    assert!(refusal(&without).starts_with("P_DYNAMIC"));
    for text in [
        without.replace("ground G", "analysis sparse-dc extra\nground G"),
        without.replace("ground G", "analysis sparse-dc\nground G"),
        PASSIVE.replace("time 0.1", "analysis sparse-dc\ntime 0.1"),
    ] {
        assert!(
            refusal(&text)
                .contains("P_SYNTAX invalid, repeated or unsupported DC physics statement")
        );
    }
    assert_eq!(
        refusal(&format!("{PASSIVE}voltage-sensor Sense A B\n")),
        "line 15: P_SPARSE_DC_TOPOLOGY Sense: sparse DC admits only fixed resistors and independent DC voltage sources"
    );
    assert_eq!(
        refusal(&PASSIVE.replace("Feed S A 6", "Feed S A 0")),
        "line 11: P_RANGE expected strictly positive ohm"
    );
    assert_eq!(
        refusal(&PASSIVE.replace("time 0.1 s 0.325 s", "time 1 s 256 s")),
        "P_LIMIT sparse DC permits at most 256 output samples"
    );
    assert_eq!(
        refusal(&" ".repeat(PHYSICS_LIMIT + 1)),
        "P_LIMIT physics text exceeds 64 KiB"
    );

    let mut crowded = String::from(PASSIVE);
    for i in 0..63 {
        writeln!(crowded, "voltage Z{i} A B 2 V").unwrap();
    }
    assert!(
        refusal(&crowded)
            .ends_with("P_LIMIT sparse DC permits at most 64 independent DC voltage sources")
    );
}

#[test]
fn quiet_ground_audits_a_bilinear_mesh_and_nonzero_both_axis_currents() {
    let mut text =
        String::from("ruat-physics 1\nanalysis sparse-dc\ntime 0.25 s 0.25 s\nground GND\n");
    let key = |prefix: char, i: usize| {
        let base = b"0123456789abcdefghijklmnopqrstuvwxyz";
        format!(
            "{prefix}{}{}",
            char::from(base[i / 36]),
            char::from(base[i % 36])
        )
    };
    let node = |row, col| key('n', 9 * row + col);
    for r in 0..9 {
        for c in 0..9 {
            writeln!(text, "node {}", node(r, c)).unwrap();
        }
    }
    for r in 0..9 {
        for c in 0..9 {
            let a = node(r, c);
            if c < 8 {
                writeln!(
                    text,
                    "resistor {} {a} {} 1 ohm",
                    key('r', 8 * r + c),
                    node(r, c + 1)
                )
                .unwrap();
            }
            if r < 8 {
                writeln!(
                    text,
                    "resistor {} {a} {} 2 ohm",
                    key('s', 9 * r + c),
                    node(r + 1, c)
                )
                .unwrap();
            }
        }
    }
    let edge = (0..=8)
        .map(|c| (0, c))
        .chain((1..=8).map(|r| (r, 8)))
        .chain((0..8).rev().map(|c| (8, c)))
        .chain((1..8).rev().map(|r| (r, 0)))
        .collect::<Vec<_>>();
    // These ideal drops fix the bilinear perimeter V(r,c)=r*c/8.
    // With uniform horizontal R=1 and vertical R=2 that field also
    // satisfies both centered second differences throughout the interior.
    for (i, pair) in edge.windows(2).enumerate() {
        let (r, c) = pair[0];
        let (s, d) = pair[1];
        let dv = (r * c) as i32 / 8 - (s * d) as i32 / 8;
        writeln!(
            text,
            "voltage {} {} {} {dv} V",
            key('f', i),
            node(r, c),
            node(s, d)
        )
        .unwrap();
    }
    text.push_str("voltage v00 n00 GND 0 V\n");
    let out = run(&text);
    assert!(
        out.json()
            .contains(r#""quotient_unknowns":49,"triplet_count":364,"csr_nnz":217"#)
    );
    let raw = out
        .audit_csv()
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .take_while(|r| r[0] == "0")
        .collect::<Vec<_>>();
    let mut ground_terms = Vec::new();
    for row in raw.iter().filter(|row| row[1] == "branch") {
        let i: f64 = row[6].parse().unwrap();
        if row[3] == "GND" {
            ground_terms.push(i);
        }
        if row[4] == "GND" {
            ground_terms.push(-i);
        }
    }
    assert_eq!(ground_terms.len(), 1);
    let [v_ground_branch, i_ground_branch, p_ground_branch] = reading(&out, "v00");
    assert_eq!(v_ground_branch, 0.);
    assert_eq!(p_ground_branch, 0.);
    assert_eq!(ground_terms[0], -i_ground_branch);
    assert!(ground_terms[0].abs() <= 2e-12 + 2e-10 * i_ground_branch.abs());
    let found = raw
        .iter()
        .find(|row| row[1] == "node" && row[2] == node(4, 3))
        .unwrap();
    near(found[5].parse().unwrap(), 1.5);
    oriented(reading(&out, &key('r', 8 * 4 + 3)), [-0.5, -0.5, 0.25]);
    oriented(
        reading(&out, &key('s', 9 * 4 + 3)),
        [-0.375, -0.1875, 0.0703125],
    );
}

#[test]
fn same_csr_correction_lands_raw_32_square_work_without_adjusting_the_ledger() {
    let mut deck =
        String::from("ruat-physics 1\nanalysis sparse-dc\ntime 0.25 s 0.25 s\nground GND\n");
    let id = |prefix: char, n: usize| {
        let base = b"0123456789abcdefghijklmnopqrstuvwxyz";
        format!(
            "{prefix}{}{}",
            char::from(base[n / 36]),
            char::from(base[n % 36])
        )
    };
    let node = |r, c| id('n', 32 * r + c);
    for r in 0..32 {
        for c in 0..32 {
            writeln!(deck, "node {}", node(r, c)).unwrap();
        }
    }
    for r in 0..32 {
        for c in 0..32 {
            let a = node(r, c);
            if c < 31 {
                writeln!(
                    deck,
                    "resistor {} {a} {} 1 ohm",
                    id('r', 31 * r + c),
                    node(r, c + 1)
                )
                .unwrap();
            }
            if r < 31 {
                writeln!(
                    deck,
                    "resistor {} {a} {} 2 ohm",
                    id('s', 32 * r + c),
                    node(r + 1, c)
                )
                .unwrap();
            }
        }
    }
    for r in 0..31 {
        writeln!(
            deck,
            "voltage {} {} {} 0 V",
            id('l', r),
            node(r, 0),
            node(r + 1, 0)
        )
        .unwrap();
        writeln!(
            deck,
            "voltage {} {} {} 0 V",
            id('q', r),
            node(r, 31),
            node(r + 1, 31)
        )
        .unwrap();
    }
    deck.push_str("voltage v00 n00 GND 0 V\nvoltage v01 n0v GND 31 V\n");
    assert_eq!(deck.len(), 64385);
    let out = run(&deck);
    assert!(
        out.json()
            .contains(r#""quotient_unknowns":960,"triplet_count":7496,"csr_nnz":4676"#)
    );
    let rows = out
        .audit_csv()
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .take_while(|row| row[0] == "0")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 3073);
    let nodes = rows
        .iter()
        .filter(|row| row[1] == "node")
        .map(|row| (row[2], row[5].parse::<f64>().unwrap()))
        .collect::<std::collections::BTreeMap<_, _>>();
    for r in 0..32 {
        for c in 0..32 {
            near(nodes[node(r, c).as_str()], c as f64);
        }
    }
    let [mut delivered, mut heat, mut ground] = [0., 0., 0.];
    let mut anchors = 0;
    for row in rows.iter().filter(|row| row[1] == "branch") {
        let v: f64 = row[5].parse().unwrap();
        let i: f64 = row[6].parse().unwrap();
        let p: f64 = row[7].parse().unwrap();
        assert_eq!(v, nodes[row[3]] - nodes[row[4]]);
        assert_eq!(p, v * i);
        match row[2].as_bytes()[0] {
            b'r' => {
                near(i, -1.);
                heat += i * i;
            }
            b's' => {
                near(i, 0.);
                heat += 2. * i * i;
            }
            b'l' | b'q' | b'v' => delivered -= v * i,
            _ => unreachable!("fixture has only the explicit authored lanes"),
        }
        if row[4] == "GND" {
            assert!(matches!(row[2], "v00" | "v01"));
            anchors += 1;
            ground -= i;
        }
    }
    assert_eq!(anchors, 2);
    assert!(ground.abs() <= 2e-12 + 2e-10 * 64.);
    oriented(reading(&out, "v00"), [0., 32., 0.]);
    oriented(reading(&out, "v01"), [31., -32., -992.]);
    assert!((delivered - heat).abs() <= 2e-11);
    assert!((heat - 992.).abs() <= 2e-11);
    assert!(out.waves.signal("P_balance").unwrap().values()[1].abs() <= 2e-11);
    assert!(out.waves.signal("E_balance").unwrap().values()[1].abs() <= 2e-11);
    let numeric = |key| {
        let suffix = out.json().split_once(key).unwrap().1;
        suffix
            .split([',', '}'])
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(numeric(r#""max_abs_power_balance_w":"#) <= 2e-11);
    assert!(numeric(r#""relative_residual":"#) <= 1e-14);
    assert!((1. ..=3832.).contains(&numeric(r#""iterations":"#)));
}
