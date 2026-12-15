use ruat::graph::{BoundaryKind, Graph, GraphRun, GraphSession, ObservableBoundary, SessionStatus};

const PID: &str = include_str!("v05_session_pid.graph");
const MIXED: &str = include_str!("v05_session_multirate.graph");
const ADAPTIVE: &str = include_str!("v05_session_adaptive.graph");

fn interrupt_simulation(source: &str) -> (GraphRun, Vec<ObservableBoundary>) {
    let mut session = GraphSession::new(Graph::parse(source).unwrap()).unwrap();
    assert_eq!(session.status(), SessionStatus::Paused);
    assert!(session.times().is_empty());
    assert!(session.latest().is_none());
    assert_eq!(
        session.channels().len(),
        Graph::parse(source)
            .unwrap()
            .blocks()
            .filter(|b| b.kind == "scope")
            .count()
    );
    let initial_work = session.remaining_work();
    assert!(session.advance().unwrap().is_none());
    assert_eq!(session.remaining_work(), initial_work);
    let mut stamps = Vec::new();

    while session.status() != SessionStatus::Finished {
        let old_work = session.remaining_work();
        let sample = if stamps.len().is_multiple_of(4) {
            assert_eq!(session.status(), SessionStatus::Paused);
            session.step().unwrap().unwrap()
        } else {
            session.resume().unwrap();
            // Changing control status alone cannot perform work or publish.
            assert_eq!(session.remaining_work(), old_work);
            assert!(session.step().is_err());
            let s = session.advance().unwrap().unwrap();
            session.pause();
            s
        };
        assert_eq!(sample.index, stamps.len());
        assert_eq!(session.latest(), Some(sample));
        assert_eq!(session.times().last().copied(), Some(sample.time));
        assert_eq!(
            session.channels().next().unwrap().values.len(),
            stamps.len() + 1
        );
        let remaining = session.remaining_work();
        assert!(remaining < old_work);
        assert!(session.advance().unwrap().is_none(), "not running");
        assert_eq!(session.remaining_work(), remaining);
        stamps.push(sample);
    }
    let expected = Graph::parse(source).unwrap().run().unwrap();
    assert_eq!(session.times(), expected.waves.time());
    assert_eq!(session.events().len(), expected.events.len());
    assert_eq!(session.ticks().count(), expected.ticks.len());
    for (name, stamps) in session.ticks() {
        assert_eq!(stamps, expected.ticks[name]);
    }
    let run = session.into_run().unwrap();
    let last = stamps.last().unwrap();
    assert_eq!(
        (last.accepted_steps, last.rejected_steps),
        (run.accepted, run.rejected)
    );
    assert_eq!(
        run.json(),
        expected.json(),
        "same events and solver counters"
    );
    assert_eq!(run.waves.csv(), expected.waves.csv(), "same full waveforms");
    (run, stamps)
}

#[test]
fn pid_pause_and_step_follow_the_independent_closed_loop_curve() {
    let (run, stamps) = interrupt_simulation(PID);
    assert_eq!(stamps[0].time, 0.);
    assert_eq!(stamps.last().unwrap().time, 1.5);
    assert_eq!(stamps.len(), 15001);
    assert!(
        stamps
            .iter()
            .all(|s| s.kind == BoundaryKind::Calendar && s.events == 0)
    );
    assert_eq!((run.accepted, run.rejected), (15000, 0));
    let scope = run.waves.signal("output").unwrap();
    for (&t, &actual) in scope.time().iter().zip(scope.values()) {
        let u = (t - 0.2).max(0.);
        let expected = 1. - (-3. * u).exp() / 3. - 2. * (-6. * u).exp() / 3.;
        assert!((actual - expected).abs() < 1e-4);
    }
}

#[test]
fn asynchronous_clocks_and_localized_resets_keep_bdf_history_and_order() {
    let (run, stamps) = interrupt_simulation(MIXED);
    assert_eq!(stamps.last().unwrap().time, 0.9);
    assert_eq!(run.events.len(), 8);
    assert!(stamps.iter().any(|s| s.kind == BoundaryKind::Event));
    for (pair, t) in run
        .events
        .as_chunks::<2>()
        .0
        .iter()
        .zip([0.23, 0.43, 0.63, 0.83])
    {
        assert_eq!(
            [pair[0].id.as_str(), pair[1].id.as_str()],
            ["a_reset", "z_reset"]
        );
        assert_eq!(pair[0].time, pair[1].time);
        assert!((pair[0].time - t).abs() < 1e-11);
        for event in pair {
            assert!((event.before - 0.23).abs() < 1e-11);
            assert_eq!(event.after, 0.03);
        }
        let boundary = stamps.iter().find(|s| s.time == pair[0].time).unwrap();
        assert_eq!(boundary.events, 2);
    }
    assert_eq!(run.ticks["delay_x"].len(), 13);
    assert_eq!(run.ticks["sampled"].len(), 9);
    assert!(
        run.ticks["delay_x"]
            .iter()
            .all(|t| (t / 0.07 - (t / 0.07).round()).abs() < 1e-13)
    );
    assert!(
        run.ticks["sampled"]
            .iter()
            .all(|t| (t / 0.11 - (t / 0.11).round()).abs() < 1e-13)
    );
    assert_eq!(run.ticks["delay_x"][11], run.ticks["sampled"][7]);
    let output = run.waves.signal("voltage").unwrap();
    let integral = run.waves.signal("held_integral").unwrap();
    for (&t, (&v, &w)) in output
        .time()
        .iter()
        .zip(output.values().iter().zip(integral.values()))
    {
        let resets = run
            .events
            .iter()
            .filter(|e| e.id == "z_reset" && e.time <= t)
            .count();
        assert!((v - (t - 0.2 * resets as f64)).abs() < 1e-11, "t={t} v={v}");
        assert!((w - (t - 0.22).max(0.)).abs() < 1e-11, "t={t} w={w}");
    }
}

#[test]
fn adaptive_rejections_persist_through_pauses() {
    let (run, _) = interrupt_simulation(ADAPTIVE);
    assert!(run.rejected > 0);
    assert!(run.accepted > 3);
    let x = run.waves.signal("voltage").unwrap();
    for (&t, &v) in x.time().iter().zip(x.values()) {
        assert!((v - (-30. * t).exp()).abs() < 1e-10);
    }
}

#[test]
fn reset_exactly_at_calendar_stamp_is_not_published_twice() {
    let source = "ruat-graph 1\ntime 1 2\nsolver bdf2\nblock u constant V/s 1\nblock x integrator V -1\nblock y scope V\nwire u x\nwire x y\nevent edge x rising 0 -1";
    let (run, samples) = interrupt_simulation(source);
    assert_eq!(run.waves.time(), [0., 1., 2.]);
    assert_eq!(
        samples
            .iter()
            .map(|s| (s.kind, s.events))
            .collect::<Vec<_>>(),
        [
            (BoundaryKind::Calendar, 0),
            (BoundaryKind::Calendar, 1),
            (BoundaryKind::Calendar, 1),
        ]
    );
    assert_eq!(run.waves.signal("y").unwrap().values(), [-1., -1., -1.]);
}

#[test]
fn error_is_terminal_and_does_not_publish_a_partial_boundary() {
    let source = "ruat-graph 1\ntime 0.1 0.5\nblock n constant V 2\nblock d step 1 0.2 1 0\nblock q divide V V 1\nblock y scope V\nwire n q.0\nwire d q.1\nwire q y";
    let mut s = GraphSession::new(Graph::parse(source).unwrap()).unwrap();
    assert_eq!(s.step().unwrap().unwrap().time, 0.);
    s.resume().unwrap();
    assert_eq!(s.advance().unwrap().unwrap().time, 0.1);
    let problem = s.advance().unwrap_err();
    assert!(problem.contains("division by zero"));
    assert_eq!(s.status(), SessionStatus::Failed);
    assert_eq!(s.failure(), Some(problem.as_str()));
    assert_eq!(s.times(), [0., 0.1]);
    assert_eq!(s.channels().next().unwrap().values, [2., 2.]);
    let remaining = s.remaining_work();
    s.pause();
    assert_eq!(s.step().unwrap_err(), problem);
    assert_eq!(s.resume().unwrap_err(), problem);
    assert_eq!(s.remaining_work(), remaining);
    assert_eq!(s.into_run().unwrap_err(), problem);
}

#[test]
fn paused_bdf2_preserves_history_instead_of_restarting_backward_euler() {
    let source = "ruat-graph 1\ntime 0.1 0.5\nsolver bdf2\nblock rate gain V/s -1 1/s\nblock x integrator V 1\nblock y scope V\nwire x rate\nwire rate x\nwire x y";
    let mut graph = GraphSession::new(Graph::parse(source).unwrap()).unwrap();
    assert_eq!(graph.step().unwrap().unwrap().time, 0.);
    graph.resume().unwrap();
    assert_eq!(graph.advance().unwrap().unwrap().time, 0.1);
    graph.pause();
    let first = 1. / 1.1;
    assert!((graph.channels().next().unwrap().values[1] - first).abs() < 1e-13);
    let boundary = graph.step().unwrap().unwrap();
    let second = (4. * first - 1.) / (3. + 2. * 0.1);
    assert_eq!(boundary.time, 0.2);
    assert_eq!(graph.status(), SessionStatus::Paused);
    let actual = graph.channels().next().unwrap().values[2];
    assert!((actual - second).abs() < 1e-13);
    assert!(
        (actual - first / 1.1).abs() > 0.002,
        "backward-Euler restart would have been detectable"
    );
}
