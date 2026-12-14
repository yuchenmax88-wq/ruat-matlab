use ruat::control::{Pid, Stability, Transfer};

fn transfer(num: &[f64], den: &[f64]) -> Transfer {
    Transfer::new(num.to_vec(), den.to_vec()).unwrap()
}

#[test]
fn exact_imaginary_axis_quartics_are_not_classified_on_either_side() {
    // (s^2 + w2)(s^2 + b*s + c) has roots ±i*sqrt(w2).
    for w2 in 1..=6 {
        for b in 1..=10 {
            for c in 1..=10 {
                let (w2, b, c) = (f64::from(w2), f64::from(b), f64::from(c));
                let a = [1., b, c + w2, b * w2, c * w2];
                assert_eq!(
                    transfer(&[1.], &a).stability(0.).unwrap(),
                    Stability::Boundary,
                    "{a:?}"
                );
            }
        }
    }
}

#[test]
fn shifted_or_nearly_repeated_poles_respect_the_margin() {
    let a = 2_f64.powi(-40);
    for b in [a, -a] {
        // Complex pair with exact real part -b/2, regardless of sqrt rounding.
        let system = transfer(&[1.], &[1., b, 1.]);
        let side = if b > 0. {
            Stability::Stable
        } else {
            Stability::Unstable
        };
        assert_eq!(system.stability(a / 4.).unwrap(), side);
        assert_eq!(system.stability(a / 2.).unwrap(), Stability::Boundary);
        assert_eq!(system.stability(a).unwrap(), Stability::Boundary);
    }

    // (s+1)^3, and (s+1)^2(s+1+delta): the pole iteration need not
    // resolve individual repeated roots to certify a strict stable margin.
    for delta in [0., 2_f64.powi(-40)] {
        let p = transfer(&[1.], &[1., 3. + delta, 3. + 2. * delta, 1. + delta]);
        assert_eq!(p.stability(0.5).unwrap(), Stability::Stable);
    }

    // Also test a real pole deep inside the absolute scale of a unit coefficient.
    for (constant, expected) in [(1e-300, Stability::Stable), (-1e-300, Stability::Unstable)] {
        let p = transfer(&[1.], &[1., constant]);
        assert_eq!(p.stability(1e-301).unwrap(), expected);
        assert_eq!(p.stability(1e-300).unwrap(), Stability::Boundary);
    }

    // A right-half-plane pole must not be hidden by a simultaneous axis pole.
    assert_eq!(
        transfer(&[1.], &[1., -1., 0.]).stability(0.).unwrap(),
        Stability::Unstable
    );

    assert_eq!(
        transfer(&[1.], &[1., 0., -1.]).stability(0.).unwrap(),
        Stability::Unstable
    );
    assert_eq!(
        transfer(&[1.], &[-1., -2., -1.]).stability(0.5).unwrap(),
        Stability::Stable
    );
    assert_eq!(
        transfer(&[1.], &[1., 0., 2., 0., 1.])
            .stability(0.)
            .unwrap(),
        Stability::Boundary
    );

    // Exact shift cancellation in a repeated root forces the inconclusive result.
    assert_eq!(
        transfer(&[1.], &[1., 2., 1.]).stability(1.).unwrap(),
        Stability::Boundary
    );
}

#[test]
fn interconnections_are_invariant_to_common_coefficient_scale() {
    fn close(actual: f64, expected: f64) {
        assert!(
            (actual / expected - 1.).abs() < 1e-14,
            "{actual} vs {expected}"
        );
    }
    for (n, d) in [(1e-200, 1e-150), (1e150, 1e200)] {
        let small_gain = transfer(&[n], &[d]);
        close(
            small_gain
                .series(&small_gain)
                .unwrap()
                .frequency(0.)
                .unwrap()
                .re,
            1e-100,
        );
    }

    let g = transfer(&[1e-130], &[1e-80]);
    let h = transfer(&[-0.5e-220], &[-1e-220]);
    // G/(1+GH) = 1e-50 / (1 + 0.5e-50).
    close(
        g.feedback(&h).unwrap().frequency(0.).unwrap().re,
        1e-50 / (1. + 0.5e-50),
    );

    // Do not erase a nonzero transfer when the chosen representation cannot retain it.
    let too_small = transfer(&[1e-250], &[1.]);
    assert!(too_small.series(&too_small).is_err());

    // A tiny but exactly representable product should not be rejected needlessly.
    let tiny = f64::from_bits(1);
    let g = transfer(&[tiny], &[1.]);
    assert_eq!(
        g.series(&transfer(&[1.], &[1.]))
            .unwrap()
            .frequency(0.)
            .unwrap()
            .re,
        tiny
    );
}

#[test]
fn bode_preserves_explicit_undefined_notch_behavior() {
    let notch = transfer(&[1., 0., 1.], &[1., 1., 1.]);
    let at_zero = notch.frequency(1.).unwrap();
    assert_eq!((at_zero.re, at_zero.im), (0., 0.));
    assert!(notch.bode(&[0.99, 1., 1.01]).is_err());
    for point in notch.bode(&[0.99, 1.01]).unwrap() {
        // |H(iw)| = |1-w²| / hypot(1-w²,w)
        let difference = 1. - point.omega * point.omega;
        let expected = 20. * (difference.abs() / difference.hypot(point.omega)).log10();
        assert!((point.db - expected).abs() < 1e-12);
    }
}

#[test]
fn exact_pid_filter_update_retains_small_and_large_time_limits() {
    let pid = Pid::new(0., 0., 1., 1., -1e12, 1e12).unwrap();
    // The exact ZOH solution of x' = e - x at t=40 is
    // e + (x(0)-e)*exp(-40); evaluating as x(0) plus the step loses e.
    let (_, long) = pid.sample(1e-8, [0., 1e10], 40.).unwrap();
    let expected = 5.2483542552915885e-8;
    assert!((long[1] - expected).abs() < 1e-22, "{long:?}");

    // For small t keep the small increment via expm1, not 1 - exp(-t).
    let (_, short) = pid.sample(1e10, [0., 0.], 1e-16).unwrap();
    assert!((short[1] - 1e-6).abs() < 1e-21, "{short:?}");
}

#[test]
fn higher_order_routh_rows_keep_zero_padding() {
    // (s²+2s+1)(s²+5s+3)(s²+3s+2)
    let stable = [1., 10., 37., 67., 64., 31., 6.];
    // (s²+2s+6)(s²+2)(s²+3s+4)(s+1)
    let axis = [1., 6., 23., 54., 92., 108., 100., 48.];
    assert_eq!(
        transfer(&[1.], &stable).stability(0.).unwrap(),
        Stability::Stable
    );
    assert_eq!(
        transfer(&[1.], &axis).stability(0.).unwrap(),
        Stability::Boundary
    );

    fn multiply(polynomial: &[f64], factor: &[f64]) -> Vec<f64> {
        let mut out = vec![0.; polynomial.len() + factor.len() - 1];
        for (i, a) in polynomial.iter().enumerate() {
            for (j, b) in factor.iter().enumerate() {
                out[i + j] += a * b;
            }
        }
        out
    }

    for degree in 2..=12 {
        for (base, expected) in [
            ([1., 3., 2.], Stability::Stable),    // roots -1 and -2
            ([1., 0., 2.], Stability::Boundary),  // imaginary pair
            ([1., -1., 4.], Stability::Unstable), // pair with real part +1/2
        ] {
            let mut p = base.to_vec();
            if degree % 2 == 1 {
                p = multiply(&p, &[1., 2.]);
            }
            let stable_factors = [[1., 2., 5.], [1., 3., 2.], [1., 4., 8.]];
            for k in 0..(degree - 2) / 2 {
                p = multiply(&p, &stable_factors[k % stable_factors.len()]);
            }
            assert_eq!(p.len(), degree + 1);
            for margin in [0., 0.125] {
                assert_eq!(
                    transfer(&[1.], &p).stability(margin).unwrap(),
                    expected,
                    "degree={degree}, margin={margin}, polynomial={p:?}"
                );
            }
        }
    }
}
