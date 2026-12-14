use super::*;
use crate::{Catalog, Database, Matrix, Model, Workspace};
fn simulate(text: &str) -> GraphRun {
    Graph::parse(text).unwrap().run().unwrap()
}
fn series(text: &str) -> Vec<f64> {
    simulate(text).waves.signal("y").unwrap().values().to_vec()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-11, "{a} vs {b}")
}

#[test]
fn compile_before_execution() {
    let file = include_str!("../../projects/minimal.graph");
    let g = Graph::parse(file).unwrap();
    let r = g.run().unwrap();
    assert_eq!(r.waves.signal("y").unwrap().values(), [6.; 4]);
    assert_eq!(r.accepted, 0);
    for (bad, code) in [
        ("", "G_MISSING"),
        ("wire u triple.1", "G_PORT"),
        ("wire u triple\nwire u triple", "G_DRIVER"),
        ("wire triple triple", "G_LOOP"),
    ] {
        assert!(
            Graph::parse(&file.replace("wire u triple", bad))
                .unwrap_err()
                .contains(code)
        );
    }
    assert!(
        Graph::parse(&file.replace("mV", "mA"))
            .unwrap_err()
            .contains("G_TYPE")
    );
    assert!(Graph::parse(&file.replace("graph 1", "graph 2")).is_err());
    assert_eq!(
        g.blocks().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        ["u", "triple", "y"]
    );
    let file = "ruat-graph 1\ntime 1 1\nblock a scope V\nblock b gain V 2\nblock c gain V 1\nwire b a\nwire b c\nwire c b";
    let msg = Graph::parse(file).unwrap_err();
    assert!(msg.contains("c.0 -> b.0") && msg.contains("b.0 -> c.0") && !msg.contains("a.0"));
}

#[test]
fn ports_kinds_and_review_evidence_are_not_implicit() {
    let p = Port::real("V").unwrap();
    let m: Numeric = Matrix::from_csv("2000").unwrap().into();
    assert_eq!(p.scalar_si(&m, "mV").unwrap(), 2.);
    for u in ["", "1", "A"] {
        assert!(p.scalar_si(&m, u).is_err())
    }
    let row: Numeric = Matrix::from_csv("2,3").unwrap().into();
    assert!(p.scalar_si(&row, "V").is_err());
    let z = Numeric::complex(m.real().clone(), m.real().clone()).unwrap();
    assert!(p.scalar_si(&z, "V").is_err());
    assert_ne!(Port::real("Hz").unwrap(), Port::real("rad/s").unwrap());
    let db = "id\trevision\tvalue\tunit\treview\tsource\tconditions\nSpeed\t1\t-2\trad/s\treviewed\tlegacy\tdemo\n";
    let data = Database::parse(db).unwrap().inspect(None).unwrap();
    assert!(
        data.contains(r#""review_evidence":"missing""#)
            && data.contains(r#""identity_verified":false"#)
    );
    assert!(Database::parse(&db.replace("rad/s", "Hz")).is_err());
    let g = "ruat-graph 1\ntime 1 0\nblock t constant degC 20\nblock s constant degF 50\nblock d difference K degC\nblock y scope K\nwire t d\nwire s d.1\nwire d y";
    close(series(g)[0], 10.);
    assert!(Graph::parse(&g.replace("difference K degC", "sum K +-")).is_err());
}

#[test]
fn legacy_data_and_diagnostics() {
    let g = "ruat-graph 1\ntime 1 1\nblock u constant V 1e999";
    let db = Catalog::parse(include_str!("../../data/catalog.tsv")).unwrap();
    let mut ws =
        Workspace::parse("ruat-workspace 2\ncomplex\tz\t1\t1\t1\t2\nhistory\tz=0").unwrap();
    let before = ws.encode();
    let a = ws.execute_checked("z=2;\nx=1e999").unwrap_err();
    let b = Model::checked(&db, "ruat 1\nstep 1e999 1").unwrap_err();
    let c = Graph::checked(g).unwrap_err();
    assert_eq!([a.code, b.code, c.code], ["E_FINITE"; 3]);
    assert_eq!([a.line, b.line, c.line], [Some(2), Some(2), Some(3)]);
    assert_eq!(ws.encode(), before);
    assert_eq!(ws.numeric("z").unwrap().imaginary().unwrap().values(), [2.]);
    for file in [
        "ruat-workspace 3",
        "ruat-workspace 1\ncomplex\tz\t1\t1\t1\t2",
    ] {
        assert!(Workspace::parse(file).is_err())
    }
    let legacy = include_str!("../../projects/filter.ruat");
    assert!(crate::Project::parse(&legacy.replacen("ruat 2", "ruat 3", 1)).is_err());
    let proj = crate::Project::parse(legacy).unwrap();
    let expected = proj.run().unwrap();
    let saved = proj.encode();
    let restored = crate::Project::parse(&saved).unwrap().run().unwrap();
    assert_eq!(
        crate::report::json(&expected),
        crate::report::json(&restored)
    );
    assert_eq!(crate::report::csv(&expected), crate::report::csv(&restored));
}

#[test]
fn two_rates_expose_old_buffers_before_any_write() {
    let g = "ruat-graph 1
time .012 .012
block one constant 1 1
block ten constant 1 10
block a delay 1 .002 0
block b delay 1 .003 0
block add sum 1 ++
block combine sum 1 +++
block y scope 1
block z scope 1
wire a add
wire one add.1
wire a combine
wire b combine.1
wire ten combine.2
wire add a
wire combine b
wire a y
wire b z";
    let r = simulate(g);
    assert_eq!((r.ticks["a"].len(), r.ticks["b"].len()), (7, 5));
    assert_eq!(
        r.waves.signal("y").unwrap().values(),
        [0., 1., 1., 2., 3., 4., 4., 5., 6.]
    );
    assert_eq!(
        r.waves.signal("z").unwrap().values(),
        [0., 0., 10., 10., 21., 21., 34., 34., 48.]
    );
    assert_eq!(
        Waveforms::parse_csv(&r.waves.csv()).unwrap().time(),
        r.waves.time()
    );
}

#[test]
fn source_discontinuities_use_left_derivatives_and_right_samples() {
    let g = "ruat-graph 1
time 0.1 1
block u step V/s .5 0 1
block x integrator V 0
block y scope V
block source scope V/s
wire u x
wire x y
wire u source";
    let r = simulate(g);
    close(*r.waves.signal("y").unwrap().values().last().unwrap(), 0.5);
    assert_eq!(r.waves.signal("source").unwrap().values()[5], 1.);
    close(
        *series(&g.replace("step V/s .5 0 1", "pulse V/s .03 .2 1 0"))
            .last()
            .unwrap(),
        0.15,
    );
    let sine = g.replace("step V/s .5 0 1", "sine V/s 2 1 0 1");
    close(*series(&sine).last().unwrap(), 1.);
}

#[test]
fn adaptive_rejections_do_not_clock_held_values() {
    let g = "ruat-graph 1
time .3 1
solver rk45 1e-11 1e-11 1e-8 .5
block x integrator V 1
block f gain V/s -20 1/s
block noisy random V .3 42 -1 2
block store delay V .3 0
block first scope V
block second scope V
block y scope V
wire x f
wire f x
wire noisy store
wire noisy first
wire store second
wire x y";
    let r = simulate(g);
    let other = simulate(&g.replace("rk45 1e-11 1e-11 1e-8 .5", "rk4"));
    assert!(r.rejected > 0);
    assert_eq!(r.ticks, other.ticks);
    assert_eq!(r.ticks["noisy"].len(), 4);
    assert_eq!(r.waves.time().last(), Some(&1.));
    let raw = r.waves.signal("first").unwrap().values();
    assert_eq!(raw, other.waves.signal("first").unwrap().values());
    assert_eq!(
        r.waves.signal("second").unwrap().values(),
        [0., raw[0], raw[1], raw[2], raw[2]]
    );
    for (&t, &x) in r
        .waves
        .time()
        .iter()
        .zip(r.waves.signal("y").unwrap().values())
    {
        close(x, (-20. * t).exp())
    }
    assert!(
        Graph::parse(&g.replace("1e-8 .5", ".2 .5"))
            .unwrap()
            .run()
            .unwrap_err()
            .contains("minimum step")
    );
}

#[test]
fn zero_crossings_reset_before_sampling_and_rearm() {
    let g = "ruat-graph 1
time .4 1.25
block u constant V/s 1
block f gain V/s -1
block x integrator V 0
block z integrator V 0
block y scope V
block out scope V
block d hold V .5
wire u x
wire u f
wire f z
wire x y
wire x d
wire d out
event high x rising .5 0
event low z falling -.5 0";
    let r = simulate(g);
    assert_eq!(r.events.len(), 4);
    for (e, (id, t)) in
        r.events
            .iter()
            .zip([("high", 0.5), ("low", 0.5), ("high", 1.), ("low", 1.)])
    {
        assert_eq!(e.id, id);
        close(e.time, t);
        close(e.before.abs(), 0.5);
        assert_eq!(e.after, 0.);
    }
    close(*r.waves.signal("y").unwrap().values().last().unwrap(), 0.25);
    for &v in r.waves.signal("out").unwrap().values() {
        close(v, 0.)
    }
    let mid = simulate(&g.replace("hold V .5", "hold V 2"));
    assert!(mid.waves.time().iter().any(|t| (t - 0.5).abs() < 1e-11));
    let conflict = format!("{g}\nevent clash x rising .5 -1");
    assert!(
        Graph::parse(&conflict)
            .unwrap()
            .run()
            .unwrap_err()
            .contains("conflicting")
    );
}

#[test]
fn vector_routing_and_boolean_ports_are_checked() {
    let g = "ruat-graph 1
time 1 1
block a constant V 3
block b constant V 4
block bus mux V 2
block fan demux V 2
block pick selector V 2 1
block less compare 1 V lt
block inv not 1
block both and 1
block any or 1
block route switch V
block y display V
wire a bus
wire b bus.1
wire bus fan
wire bus pick
wire fan less
wire pick less.1
wire less inv
wire inv both
wire less both.1
wire both any
wire less any.1
wire any route
wire fan.1 route.1
wire a route.2
wire route y";
    assert_eq!(series(g), [4., 4.]);
    for (a, b) in [
        ("mux V 2", "mux V 3"),
        ("wire less inv", "wire a inv"),
        ("wire fan.1", "wire fan.2"),
        ("wire bus fan", "wire a fan"),
        ("2 1\nblock less", "2 2\nblock less"),
        ("V lt", "V xyz"),
    ] {
        assert!(Graph::parse(&g.replace(a, b)).is_err());
    }
}
#[test]
fn nonlinear_memory_and_sampled_integration() {
    let g = "ruat-graph 1
time 1 4
block a ramp V 1 -2
block z dead_zone V -1 1
block r relay V -1 1 -3 3
block l rate_limit V 1 2 1 -3
block c constant V/s 1
block x discrete_integrator V 2 2
block y log V
block rate scope V
block acc scope V
wire a z
wire a r
wire r l
wire c x
wire z y
wire l rate
wire x acc";
    let r = simulate(g);
    assert_eq!(r.waves.signal("y").unwrap().values(), [-1., 0., 0., 0., 1.]);
    assert_eq!(
        r.waves.signal("rate").unwrap().values(),
        [-3., -3., -3., -2., -1.]
    );
    assert_eq!(
        r.waves.signal("acc").unwrap().values(),
        [2., 2., 4., 4., 6.]
    );
    let down = g
        .replace("ramp V 1 -2", "ramp V -1 2")
        .replace("1 -3\nblock c", "1 3\nblock c");
    assert_eq!(
        simulate(&down).waves.signal("rate").unwrap().values(),
        [3., 3., 3., 1., -1.]
    );
}
#[test]
fn nonlinear_math_and_invalid_configurations() {
    let g = "ruat-graph 1
time 1 0
block a constant V -2
block b constant V 2
block x abs V
block p power V^2 V 2
block d divide V V^2 V
block y scope V
wire a x
wire x p
wire p d
wire b d.1
wire d y";
    assert_eq!(series(g), [2.]);
    let msg = Graph::parse(&g.replace("constant V 2", "constant V 0"))
        .unwrap()
        .run()
        .unwrap_err();
    assert!(msg.contains("d.0 t=0") && msg.contains("division by zero"));
    for bad in [
        "random V 0 1 0 1",
        "pulse V 1 1 0 1",
        "sine V 1 0 0 0",
        "step V NaN 1 2",
        "gain V 1 degC",
        "power V V 2",
        "divide V V V",
        "dead_zone V 1 1",
        "saturation V 1 -1",
        "relay V 1 0 1 2",
        "rate_limit V 1 0 2 1",
        "delay V -1 0",
        "hold V 0",
        "integrator V inf",
        "derivative V 0",
        "sampled_pid V 0 V 1 1 0 0 0 1",
        "pid V V 1 1 1 0 0 1",
        "transfer V V 1,2 1",
        "state_space V V 0,1 1 1 0 0",
    ] {
        assert!(
            Graph::parse(&format!("ruat-graph 1\ntime 1 0\nblock u {bad}"))
                .unwrap_err()
                .contains("G_BLOCK"),
            "{bad}"
        );
    }
}
#[test]
fn transfer_state_space_and_filtered_derivative() {
    let g = "ruat-graph 1
time .01 1
block a constant V 1
block plant transfer V V 1 1,1
block ss state_space V V -1 1 1 0 0
block diff derivative V/s 1
block y scope V
block z scope V
block d scope V/s
wire a plant
wire plant y
wire a ss
wire ss z
wire a diff
wire diff d";
    let r = simulate(g);
    for (i, &t) in r.waves.time().iter().enumerate() {
        let e = (-t).exp();
        for name in ["y", "z", "d"] {
            let want = if name == "d" { e } else { 1. - e };
            assert!((r.waves.signal(name).unwrap().values()[i] - want).abs() < 1e-9);
        }
    }
    for plant in ["transfer V V 1,2 1,1", "state_space V V -1 1 1 1 0"] {
        let direct = g
            .replace("transfer V V 1 1,1", plant)
            .replace("wire a plant", "wire plant plant");
        assert!(Graph::parse(&direct).unwrap_err().contains("G_LOOP"));
    }
    assert_eq!(
        *series(&g.replace("wire a plant", "wire plant plant"))
            .last()
            .unwrap(),
        0.
    );
}

#[test]
fn sampled_pid_changes_only_at_ticks() {
    let g = "ruat-graph 1
time 0.25 1
block u constant K 1
block c pid W K 1 1 0 0 0 3
block d sampled_pid W .5 K 1 1 0 0 0 3
block y scope W
block z scope W
wire u c
wire u d
wire c y
wire d z";
    let r = simulate(g);
    assert_eq!(
        r.waves.signal("y").unwrap().values(),
        [1., 1.25, 1.5, 1.75, 2.]
    );
    assert_eq!(
        r.waves.signal("z").unwrap().values(),
        [1., 1., 1.5, 1.5, 2.]
    );
}
