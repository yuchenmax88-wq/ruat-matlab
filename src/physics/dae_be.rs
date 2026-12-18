//! Opt-in, bounded index-one RLC backward Euler with unreduced MNA at every point.
use super::stamped_be::{LegacyPlan, strict_ratio as ratio};
use super::{
    AUDIT_BYTES, AUDIT_ROWS, Element, Physics, PhysicsRun, Result, SOURCE_LIMIT, Trace, Waveforms,
    finite, grid, mul, quote,
};
use std::{collections::BTreeMap, fmt::Write as _};

const MAX_STEPS: usize = 8192;
const MAX_SOLVE_WORK: usize = 100_000_000;
const ABS_ROW: f64 = 2e-13;
const REL_ROW: f64 = 128. * f64::EPSILON;

fn add(x: &mut f64, y: f64, what: &str) -> Result<()> {
    *x = finite(*x + y, what)?;
    Ok(())
}

fn row_close(defect: f64, scale: f64) -> Result<bool> {
    Ok(finite(defect, "DAE original equation defect")?.abs()
        <= ABS_ROW + REL_ROW * finite(scale, "DAE original equation scale")?)
}

// Signed voltage of a path in the already checked forest of fixed
// voltage sources. The spanning set is never a second numeric solver.
fn ideal_drop<'a>(
    edges: &[(&'a str, &'a str, f64)],
    from: &'a str,
    to: &str,
) -> Result<Option<f64>> {
    let mut reached = BTreeMap::from([(from, 0.)]);
    loop {
        let before = reached.len();
        for &(a, b, v) in edges {
            match (reached.get(a).copied(), reached.get(b).copied()) {
                (Some(va), None) => {
                    reached.insert(b, finite(va - v, "DAE ideal source path")?);
                }
                (None, Some(vb)) => {
                    reached.insert(a, finite(vb + v, "DAE ideal source path")?);
                }
                _ => (),
            }
        }
        if before == reached.len() {
            return Ok(reached.get(to).map(|v| -*v));
        }
    }
}

pub(super) fn validate(model: &Physics) -> Result<()> {
    let ground = model
        .ground
        .as_deref()
        .ok_or("P_GROUND missing electrical reference")?;
    if model.timing.is_none() {
        return Err("P_TIME missing time declaration".into());
    }
    if model.nodes.is_empty() {
        return Err("P_LIMIT need at least one non-reference node".into());
    }
    if model.nodes.contains(ground) {
        return Err(format!("P_ID ground {ground} is also declared as a node"));
    }
    let forbidden = model
        .controls
        .keys()
        .chain(model.sensors.keys())
        .chain(model.switches.keys())
        .chain(model.diode.iter().map(|(label, _)| label))
        .chain(
            model
                .branches
                .iter()
                .filter_map(|(name, b)| matches!(b.device, Element::Sine(_)).then_some(name)),
        )
        .min();
    if let Some(label) = forbidden {
        return Err(format!(
            "P_DAE_TOPOLOGY {label}: backward Euler admits only fixed resistors, independent DC sources and capacitor/inductor branches"
        ));
    }
    let (mut nc, mut nl, mut nv) = (0, 0, 0);
    let (mut capacitor, mut inductor) = (None, None);
    for (label, b) in &model.branches {
        for end in [&b.from, &b.to] {
            if end.as_str() != ground && !model.nodes.contains(end) {
                return Err(format!("P_PORT {label}: unknown electrical terminal {end}"));
            }
        }
        match b.device {
            Element::C { initial, .. } => {
                nc += 1;
                capacitor = Some((label, b, initial));
            }
            Element::L { initial, .. } => {
                nl += 1;
                inductor = Some((label, b, initial));
            }
            Element::V(_) => nv += 1,
            _ => (),
        }
    }
    if nc > 1 || nl > 1 || nv > SOURCE_LIMIT {
        return Err("P_LIMIT backward Euler admits at most one capacitor, one inductor and 16 independent DC sources".into());
    }
    if nc + nl == 0 {
        return Err(
            "P_DAE_TOPOLOGY backward Euler requires at least one capacitor or inductor".into(),
        );
    }
    let reachable = model.reachable(false)?;
    let floating = model
        .nodes
        .iter()
        .filter(|name| !reachable.contains(name.as_str()))
        .map(String::as_str)
        .collect::<Vec<_>>();
    if !floating.is_empty() {
        return Err(format!(
            "P_FLOATING no path to {ground}: {}",
            floating.join(", ")
        ));
    }
    let mut ideal = Vec::new();
    for (label, b) in &model.branches {
        if let Element::V(authored) = b.device {
            if let Some(fixed) = ideal_drop(&ideal, &b.from, &b.to)? {
                let defect = finite(authored - fixed, "DAE ideal voltage constraint defect")?;
                let scale = finite(
                    authored.abs() + fixed.abs(),
                    "DAE ideal voltage constraint scale",
                )?;
                let reason = if defect == 0. {
                    "compatible but non-unique"
                } else if row_close(defect, scale)? {
                    "ambiguous"
                } else {
                    "inconsistent"
                };
                return Err(format!(
                    "P_DAE_RANK {label}: {reason} ideal voltage-source cycle"
                ));
            }
            ideal.push((b.from.as_str(), b.to.as_str(), authored));
        }
    }
    if let Some((label, b, authored)) = capacitor
        && let Some(fixed) = ideal_drop(&ideal, &b.from, &b.to)?
    {
        let defect = finite(authored - fixed, "DAE capacitor initialization defect")?;
        let scale = finite(
            authored.abs() + fixed.abs(),
            "DAE capacitor initialization scale",
        )?;
        if defect == 0. {
            return Err(format!(
                "P_DAE_CONSTRAINT {label}: initial capacitor voltage is fixed by an ideal source path"
            ));
        }
        if row_close(defect, scale)? {
            return Err(format!(
                "P_DAE_RANK {label}: ambiguous capacitor initial constraint against fixed source path"
            ));
        }
        return Err(format!(
            "P_DAE_INITIAL {label}: authored capacitor voltage conflicts with the fixed source path"
        ));
    }
    if let Some((label, b, authored)) = inductor {
        let return_path = model.reachable(true)?;
        if !return_path.contains(b.from.as_str()) || !return_path.contains(b.to.as_str()) {
            return Err(if authored == 0. {
                format!(
                    "P_DAE_CONSTRAINT {label}: initial inductor current has no independent return path"
                )
            } else {
                format!(
                    "P_DAE_INITIAL {label}: nonzero initial inductor current has no independent return path"
                )
            });
        }
    }
    Ok(())
}

fn incidence(pins: [usize; 2]) -> [(usize, f64); 2] {
    [(pins[0], 1.), (pins[1], -1.)]
}

#[derive(Clone, Copy)]
struct Link<'a> {
    label: &'a str,
    from: &'a str,
    to: &'a str,
    pins: [usize; 2],
    element: Element,
    slot: Option<usize>,
}
struct Circuit<'a> {
    ids: BTreeMap<&'a str, usize>,
    links: Vec<Link<'a>>,
    cap: Option<usize>,
    ind: Option<usize>,
    n: usize,
    dim: usize,
    plan: LegacyPlan,
}

#[derive(Clone, Copy, Default)]
struct Reading {
    voltage: f64,
    current: f64,
    power: f64,
}

#[derive(Default)]
struct Defects {
    kcl: f64,
    source: f64,
    initial_c: f64,
    initial_l: f64,
    step_c: f64,
    step_l: f64,
}

impl Defects {
    fn include(&mut self, other: &Self) {
        self.kcl = self.kcl.max(other.kcl);
        self.source = self.source.max(other.source);
        self.initial_c = self.initial_c.max(other.initial_c);
        self.initial_l = self.initial_l.max(other.initial_l);
        self.step_c = self.step_c.max(other.step_c);
        self.step_l = self.step_l.max(other.step_l);
    }
}

struct Point {
    nodal: Vec<f64>,
    branch: Vec<Reading>,
    capacitor: Reading,
    inductor: Reading,
    state: [f64; 2],
    rates: [f64; 2],
    delta: [f64; 2],
    source: f64,
    resistor: f64,
    defects: Defects,
}

impl<'a> Circuit<'a> {
    fn prepare(model: &'a Physics) -> Result<Self> {
        let (plan, layout) = LegacyPlan::compile(model)?;
        let mut links = Vec::with_capacity(layout.branches.len());
        let (mut cap, mut ind) = (None, None);
        for branch in layout.branches {
            let device = &model.branches[branch.label];
            match device.device {
                Element::C { .. } => cap = Some(links.len()),
                Element::L { .. } => ind = Some(links.len()),
                _ => (),
            }
            links.push(Link {
                label: branch.label,
                from: &device.from,
                to: &device.to,
                pins: branch.pins,
                element: device.device,
                slot: branch.slot,
            });
        }
        Ok(Self {
            ids: layout.ids,
            links,
            cap,
            ind,
            n: layout.ground_index,
            dim: plan.dimension(),
            plan,
        })
    }

    fn store_values(&self) -> [f64; 2] {
        let cap = self.cap.map_or(0., |k| match self.links[k].element {
            Element::C { value, .. } => value,
            _ => 0.,
        });
        let ind = self.ind.map_or(0., |k| match self.links[k].element {
            Element::L { value, .. } => value,
            _ => 0.,
        });
        [cap, ind]
    }

    fn initial_states(&self) -> [f64; 2] {
        let cap = self.cap.map_or(0., |k| match self.links[k].element {
            Element::C { initial, .. } => initial,
            _ => 0.,
        });
        let ind = self.ind.map_or(0., |k| match self.links[k].element {
            Element::L { initial, .. } => initial,
            _ => 0.,
        });
        [cap, ind]
    }

    fn coefficients(&self, ordinal: usize, h: f64) -> Result<[f64; 2]> {
        self.plan.step_coefficients(ordinal, h)
    }

    fn value(&self, x: &[f64], i: usize) -> f64 {
        if i == self.n { 0. } else { x[i] }
    }

    fn solve(&self, ordinal: usize, h: f64, previous: [f64; 2]) -> Result<Point> {
        let assembled = self.plan.assemble(ordinal, h, previous)?;
        let (physical, rhs) = assembled.raw_rows();
        #[cfg(test)]
        capture::record(self, ordinal, h, previous, physical, rhs);
        let solved = assembled.solve_legacy(ordinal)?;
        let x = solved.as_slice();
        for (i, (row, &goal)) in physical.chunks_exact(self.dim).zip(rhs).enumerate() {
            let mut sum = 0.;
            let mut scale = goal.abs();
            for (&a, &v) in row.iter().zip(x) {
                let term = mul(a, v, "DAE original row product")?;
                add(&mut sum, term, "DAE original row sum")?;
                add(&mut scale, term.abs(), "DAE original row scale")?;
            }
            if !row_close(sum - goal, scale)? {
                return Err(format!(
                    "P_DAE_RESIDUAL step {ordinal}: original MNA row {} exceeds its bound",
                    i + 1
                ));
            }
        }
        self.audit(x, ordinal, h, previous)
    }

    fn audit(&self, x: &[f64], ordinal: usize, h: f64, previous: [f64; 2]) -> Result<Point> {
        let mut branch = Vec::with_capacity(self.links.len());
        let mut kcl = vec![(0., 0.); self.n + 1];
        let (mut source, mut loss, mut passive, mut power_scale) = (0., 0., 0., 0.);
        let mut defects = Defects::default();
        for &link in &self.links {
            let [a, b] = link.pins;
            let (va, vb) = (self.value(x, a), self.value(x, b));
            let v = finite(va - vb, "DAE actual oriented branch voltage")?;
            let current = match link.element {
                Element::R(r) => {
                    let i = ratio(v, r, "DAE physical resistor current")?;
                    add(
                        &mut loss,
                        mul(mul(r, i, "DAE resistor RI")?, i, "DAE resistor RI^2")?,
                        "DAE resistor work rate",
                    )?;
                    i
                }
                Element::V(target) => {
                    let defect = finite(v - target, "DAE physical ideal voltage row")?;
                    if !row_close(defect, va.abs() + vb.abs() + target.abs())? {
                        return Err(format!(
                            "P_DAE_RESIDUAL {}: original fixed voltage differs at step {ordinal}",
                            link.label
                        ));
                    }
                    defects.source = defects.source.max(defect.abs());
                    x[link
                        .slot
                        .ok_or("P_DAE_RANK missing ideal voltage current")?]
                }
                Element::C { .. } | Element::L { .. } => {
                    x[link.slot.ok_or("P_DAE_RANK missing storage current")?]
                }
                Element::Sine(_) => {
                    return Err("P_DAE_TOPOLOGY invalid sinusoidal branch in DAE".into());
                }
            };
            let power = mul(v, current, "DAE oriented physical branch power")?;
            if matches!(link.element, Element::V(_)) {
                add(&mut source, -power, "DAE signed source delivery")?;
            }
            add(&mut passive, power, "DAE original physical power sum")?;
            add(&mut power_scale, power.abs(), "DAE physical power scale")?;
            for (i, sign) in incidence(link.pins) {
                add(&mut kcl[i].0, sign * current, "DAE physical KCL")?;
                add(&mut kcl[i].1, current.abs(), "DAE physical KCL scale")?;
            }
            branch.push(Reading {
                voltage: v,
                current,
                power,
            });
        }
        for (&name, &i) in &self.ids {
            let (sum, scale) = kcl[i];
            if !row_close(sum, scale)? {
                return Err(format!(
                    "P_DAE_RESIDUAL {name}: original physical KCL differs at step {ordinal}"
                ));
            }
            defects.kcl = defects.kcl.max(sum.abs());
        }
        let cap = self.cap.map_or(Reading::default(), |k| branch[k]);
        let ind = self.ind.map_or(Reading::default(), |k| branch[k]);
        let stored_power = finite(cap.power + ind.power, "DAE stored power")?;
        if !row_close(passive, power_scale)?
            || !row_close(
                source - loss - stored_power,
                source.abs() + loss + cap.power.abs() + ind.power.abs(),
            )?
        {
            return Err(format!(
                "P_DAE_RESIDUAL step {ordinal}: original signed physical power does not close"
            ));
        }
        let state = [cap.voltage, ind.current];
        let values = self.store_values();
        let mut rates = [0., 0.];
        let mut delta = [0., 0.];
        for (which, (link, input)) in [(self.cap, cap.current), (self.ind, ind.voltage)]
            .into_iter()
            .enumerate()
        {
            if let Some(k) = link {
                let label = self.links[k].label;
                rates[which] = ratio(
                    input,
                    values[which],
                    "DAE storage constitutive endpoint rate",
                )?;
                let (defect, scale) = if ordinal == 0 {
                    let initial = self.initial_states()[which];
                    (
                        finite(state[which] - initial, "DAE authored initial state defect")?,
                        state[which].abs() + initial.abs(),
                    )
                } else {
                    delta[which] = finite(
                        state[which] - previous[which],
                        "DAE raw previous-state difference",
                    )?;
                    let advance = mul(h, rates[which], "DAE actual constitutive step advance")?;
                    (
                        finite(delta[which] - advance, "DAE raw constitutive step defect")?,
                        state[which].abs() + previous[which].abs() + advance.abs(),
                    )
                };
                if !row_close(defect, scale)? {
                    return Err(format!(
                        "P_DAE_RESIDUAL {label}: original storage equation differs at step {ordinal}"
                    ));
                }
                match (ordinal == 0, which) {
                    (true, 0) => defects.initial_c = defect.abs(),
                    (true, _) => defects.initial_l = defect.abs(),
                    (false, 0) => defects.step_c = defect.abs(),
                    (false, _) => defects.step_l = defect.abs(),
                }
            }
        }
        Ok(Point {
            nodal: x[..self.n].to_vec(),
            branch,
            capacitor: cap,
            inductor: ind,
            state,
            rates,
            delta,
            source,
            resistor: loss,
            defects,
        })
    }
}

fn stored(value: f64, state: f64, label: &str) -> Result<f64> {
    mul(mul(mul(0.5, value, label)?, state, label)?, state, label)
}

pub(super) fn run(model: &Physics) -> Result<PhysicsRun> {
    let (nominal, end) = model.timing.ok_or("P_TIME missing time declaration")?;
    let times = grid(nominal, end)?;
    let circuit = Circuit::prepare(model)?;
    let steps = times.len() - 1;
    if steps > MAX_STEPS
        || steps
            .checked_mul(circuit.dim.pow(3))
            .is_none_or(|work| work > MAX_SOLVE_WORK)
    {
        return Err("P_LIMIT backward Euler solve work budget exceeded".into());
    }
    if times
        .len()
        .saturating_mul(circuit.ids.len() + circuit.links.len())
        > AUDIT_ROWS
    {
        return Err("P_LIMIT electrical audit row budget exceeded".into());
    }
    let mut intervals = Vec::with_capacity(times.len());
    intervals.push(0.);
    for (k, w) in times.windows(2).enumerate() {
        let h = finite(w[1] - w[0], "DAE actual endpoint spacing")?;
        let ordinal = k + 1;
        if h <= 16. * f64::EPSILON * w[0].abs().max(w[1].abs()) {
            return Err(format!(
                "P_DAE_STEP {ordinal}: interval is too small to certify on the binary64 time grid"
            ));
        }
        circuit.coefficients(ordinal, h)?;
        intervals.push(h);
    }
    let [capacitance, inductance] = circuit.store_values();
    let mut traces = [
        ("step", "s"),
        ("Vc", "V"),
        ("Ic", "A"),
        ("IL", "A"),
        ("VL", "V"),
        ("E_source_delivered", "J"),
        ("E_resistor", "J"),
        ("E_capacitor", "J"),
        ("E_inductor", "J"),
        ("E_BE_numerical_dissipation", "J"),
        ("E_balance", "J"),
    ]
    .map(|(name, unit)| Trace {
        name: name.into(),
        unit: unit.into(),
        values: Vec::with_capacity(times.len()),
    });
    let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
    let mut previous = circuit.initial_states();
    let mut initial_rates = [0., 0.];
    let (mut initial_energy, mut source_work, mut resistor_work, mut numerical_loss) =
        (0., 0., 0., 0.);
    let (mut ec, mut el, mut max_energy) = (0., 0., 0_f64);
    let mut defects = Defects::default();
    let mut final_point = None;
    for (ordinal, (&t, &h)) in times.iter().zip(&intervals).enumerate() {
        let p = circuit.solve(ordinal, h, previous)?;
        defects.include(&p.defects);
        ec = stored(capacitance, p.state[0], "DAE capacitor energy")?;
        el = stored(inductance, p.state[1], "DAE inductor energy")?;
        if ordinal == 0 {
            initial_rates = p.rates;
            initial_energy = finite(ec + el, "DAE initial stored energy")?;
        } else {
            add(
                &mut source_work,
                mul(h, p.source, "DAE signed right-endpoint source work")?,
                "DAE accumulated source work",
            )?;
            add(
                &mut resistor_work,
                mul(h, p.resistor, "DAE right-endpoint resistor heat")?,
                "DAE accumulated resistor heat",
            )?;
            add(
                &mut numerical_loss,
                stored(
                    capacitance,
                    p.delta[0],
                    "DAE capacitor numerical dissipation",
                )?,
                "DAE numerical loss",
            )?;
            add(
                &mut numerical_loss,
                stored(inductance, p.delta[1], "DAE inductor numerical dissipation")?,
                "DAE numerical loss",
            )?;
        }
        let balance = finite(
            initial_energy + source_work - resistor_work - ec - el - numerical_loss,
            "DAE full energy balance",
        )?;
        let scale = finite(
            initial_energy.abs() + source_work.abs() + resistor_work + ec + el + numerical_loss,
            "DAE energy scale",
        )?;
        if balance.abs() > 2e-12 + 1e-10 * scale {
            return Err(format!(
                "P_DAE_RESIDUAL step {ordinal}: source work, resistor heat, stored energy and numerical dissipation do not close"
            ));
        }
        max_energy = max_energy.max(balance.abs());
        for (trace, v) in traces.iter_mut().zip([
            h,
            p.capacitor.voltage,
            p.capacitor.current,
            p.inductor.current,
            p.inductor.voltage,
            source_work,
            resistor_work,
            ec,
            el,
            numerical_loss,
            balance,
        ]) {
            trace.values.push(v);
        }
        for (&label, &i) in &circuit.ids {
            let v = circuit.value(&p.nodal, i);
            let _ = writeln!(audit, "{t},node,{label},,,{v:.24e},,");
        }
        for (link, r) in circuit.links.iter().zip(&p.branch) {
            let _ = writeln!(
                audit,
                "{t},branch,{},{},{},{:.24e},{:.24e},{:.24e}",
                link.label, link.from, link.to, r.voltage, r.current, r.power
            );
        }
        if audit.len() > AUDIT_BYTES {
            return Err("P_LIMIT electrical audit byte budget exceeded".into());
        }
        previous = p.state;
        final_point = Some(p);
    }
    let point = final_point.ok_or("P_DAE_RESIDUAL missing physical endpoint")?;
    let initial = circuit.initial_states();
    let capacitor=circuit.cap.map_or_else(||"null".into(),|k| {
        let link=circuit.links[k];
        format!(r#"{{"branch":{},"from":{},"to":{},"capacitance_f":{},"initial_voltage_v":{},"initial_dVc_dt_v_per_s":{}}}"#,
            quote(link.label),quote(link.from),quote(link.to),capacitance,initial[0],initial_rates[0])
    });
    let inductor=circuit.ind.map_or_else(||"null".into(),|k| {
        let link=circuit.links[k];
        format!(r#"{{"branch":{},"from":{},"to":{},"inductance_h":{},"initial_current_a":{},"initial_dIL_dt_a_per_s":{}}}"#,
            quote(link.label),quote(link.from),quote(link.to),inductance,initial[1],initial_rates[1])
    });
    let nodes = circuit
        .ids
        .iter()
        .map(|(&label, &i)| {
            let v = circuit.value(&point.nodal, i);
            format!("{}:{v:.24e}", quote(label))
        })
        .collect::<Vec<_>>()
        .join(",");
    let branches = circuit
        .links
        .iter()
        .zip(point.branch)
        .map(|(link, r)| {
            format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{:.24e},"current_a":{:.24e},"power_w":{:.24e}}}"#,
                quote(link.label),
                quote(link.from),
                quote(link.to),
                r.voltage,
                r.current,
                r.power
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        concat!(
            r#"{{"schema":1,"format":"ruat-physics 1","variant":"dae_backward_euler","status":"unchecked","samples":{},"#,
            r#""solver":{{"kind":"backward_euler_full_mna","dae_index":1,"unknowns":{},"steps":{},"nominal_step_s":{},"last_step_s":{},"#,
            r#""max_original_kcl_a":{},"max_source_constraint_v":{},"max_initial_c_defect_v":{},"max_initial_l_defect_a":{},"max_be_c_defect_v":{},"max_be_l_defect_a":{}}},"#,
            r#""capacitor":{},"inductor":{},"initial_energy_j":{},"final_source_energy_j":{},"final_resistor_energy_j":{},"#,
            r#""final_capacitor_energy_j":{},"final_inductor_energy_j":{},"final_be_numerical_dissipation_j":{},"max_abs_energy_defect_j":{},"final_voltages_v":{{{}}},"final_branches":{{{}}}}}"#
        ),
        times.len(),
        circuit.dim,
        steps,
        nominal,
        intervals[steps],
        defects.kcl,
        defects.source,
        defects.initial_c,
        defects.initial_l,
        defects.step_c,
        defects.step_l,
        capacitor,
        inductor,
        initial_energy,
        source_work,
        resistor_work,
        ec,
        el,
        numerical_loss,
        max_energy,
        nodes,
        branches
    );
    Ok(PhysicsRun {
        waves: Waveforms::new(times, traces.into())?,
        audit,
        json,
    })
}

#[cfg(test)]
mod capture {
    use super::{Circuit, Physics, Result, quote};
    use std::cell::Cell;

    thread_local! {
        static ACTIVE: Cell<Option<(&'static str, &'static str)>> = const { Cell::new(None) };
        static MATRIX_COUNT: Cell<usize> = const { Cell::new(0) };
    }

    const RC_PARTIAL: &str = "ruat-physics 1
analysis dae-be
time 0.125 s 0.3125 s
ground G
node X
node S
voltage Drive S G 4 V
resistor Feed S X 2 ohm
capacitor Store X G 2 F 1 V
";

    const RL_PARTIAL: &str = "ruat-physics 1
analysis dae-be
time 0.5 s 1.25 s
ground G
node S
node X
voltage Drive S G 3 V
resistor Feed S X 2 ohm
inductor Coil X G 1 H -0.75 A
";

    const RLC_PARTIAL: &str = "ruat-physics 1
analysis dae-be
time 0.125 s 0.3125 s
ground G
node Y
node S
node X
voltage Drive S G 5 V
resistor Feed S X 2 ohm
inductor Coil X Y 0.5 H -0.25 A
capacitor Store Y G 0.25 F 0.5 V
";

    const LADDER32_PARTIAL: &str = "ruat-physics 1
analysis dae-be
time 0.125 s 0.3125 s
ground G
node A00
node A01
node A02
node A03
node A04
node A05
node A06
node A07
node A08
node A09
node A10
node A11
node A12
node A13
node A14
node A15
node A16
node A17
node A18
node A19
node A20
node A21
node A22
node A23
node A24
node A25
node A26
node A27
node A28
node A29
node A30
node A31
voltage Drive A00 G 2 V
resistor R00 A00 A01 2 ohm
resistor R01 A01 A02 2 ohm
resistor R02 A02 A03 2 ohm
resistor R03 A03 A04 2 ohm
resistor R04 A04 A05 2 ohm
resistor R05 A05 A06 2 ohm
resistor R06 A06 A07 2 ohm
resistor R07 A07 A08 2 ohm
resistor R08 A08 A09 2 ohm
resistor R09 A09 A10 2 ohm
resistor R10 A10 A11 2 ohm
resistor R11 A11 A12 2 ohm
resistor R12 A12 A13 2 ohm
resistor R13 A13 A14 2 ohm
resistor R14 A14 A15 2 ohm
resistor R15 A15 A16 2 ohm
resistor R16 A16 A17 2 ohm
resistor R17 A17 A18 2 ohm
resistor R18 A18 A19 2 ohm
resistor R19 A19 A20 2 ohm
resistor R20 A20 A21 2 ohm
resistor R21 A21 A22 2 ohm
resistor R22 A22 A23 2 ohm
resistor R23 A23 A24 2 ohm
resistor R24 A24 A25 2 ohm
resistor R25 A25 A26 2 ohm
resistor R26 A26 A27 2 ohm
resistor R27 A27 A28 2 ohm
resistor R28 A28 A29 2 ohm
resistor R29 A29 A30 2 ohm
resistor R30 A30 A31 2 ohm
capacitor Store A31 G 1 F 0.5 V
";

    const SIGNED_ZERO: &str = "ruat-physics 1
analysis dae-be
time 0.125 s 0 s
ground G
node X
node S
voltage Drive S G -0 V
resistor Feed S X 1 ohm
capacitor Store X G 1 F -0 V
inductor Coil X G 1 H -0 A
";

    const ROW_SCALING_UNDERFLOW: &str = "ruat-physics 1
analysis dae-be
time 0.125 s 0 s
ground G
node X
node Y
resistor Anchor X G 1e-308 ohm
resistor Coupling X Y 1e308 ohm
capacitor Store Y G 1 F 0 V
";

    const COEFFICIENT_UNDERFLOW: &str = "ruat-physics 1
analysis dae-be
time 1e-300 s 1e-300 s
ground G
node X
resistor Return X G 1 ohm
capacitor Store X G 1e300 F 0 V
";

    const ROW_UNDERFLOW: &str = "P_NUMERIC DAE row scaling underflows";
    const COEFFICIENT_UNDERFLOW_ERROR: &str =
        "P_DAE_STEP 1: non-finite or underflowed storage coefficient";

    fn bit_array(values: &[f64]) -> String {
        let payload = values
            .iter()
            .map(|x| format!(r#""{:016x}""#, x.to_bits()))
            .collect::<Vec<_>>()
            .join(",");
        format!("[{payload}]")
    }

    fn labels(values: &[String]) -> String {
        let payload = values
            .iter()
            .map(|label| quote(label))
            .collect::<Vec<_>>()
            .join(",");
        format!("[{payload}]")
    }

    pub(super) fn record(
        circuit: &Circuit<'_>,
        sample: usize,
        h: f64,
        previous: [f64; 2],
        physical: &[f64],
        rhs: &[f64],
    ) {
        let Some((case, route)) = ACTIVE.get() else {
            return;
        };
        let dim = circuit.dim;
        assert_eq!(physical.len(), dim * dim);
        assert_eq!(rhs.len(), dim);

        let mut rows = vec![String::new(); dim];
        let mut columns = vec![String::new(); dim];
        for (&name, &slot) in &circuit.ids {
            if slot < circuit.n {
                rows[slot] = format!("kcl:{name}");
                columns[slot] = format!("voltage:{name}");
            }
        }
        for link in &circuit.links {
            if let Some(slot) = link.slot {
                rows[slot] = format!("branch:{}", link.label);
                columns[slot] = format!("current:{}", link.label);
            }
        }
        assert!(rows.iter().chain(&columns).all(|label| !label.is_empty()));

        if case == "signed_zero" {
            let zero = if route == "raw_prior" { -0_f64 } else { 0_f64 };
            assert_eq!(previous.map(f64::to_bits), [zero.to_bits(); 2]);
            for link in &circuit.links {
                if let Some(slot) = link.slot {
                    let sign = if link.label == "Drive" { 0_f64 } else { zero };
                    assert_eq!(rhs[slot].to_bits(), sign.to_bits());
                }
            }
        }

        let phase = if sample == 0 { "initial" } else { "step" };
        println!(
            concat!(
                r#"DAE_CAPTURE {{"schema":1,"case":"{}","route":"{}","event":"matrix","#,
                r#""phase":"{}","sample":{},"dim":{},"h_bits":"{:016x}","previous_bits":{},"#,
                r#""row_labels":{},"column_labels":{},"a_bits":{},"b_bits":{}}}"#
            ),
            case,
            route,
            phase,
            sample,
            dim,
            h.to_bits(),
            bit_array(&previous),
            labels(&rows),
            labels(&columns),
            bit_array(physical),
            bit_array(rhs)
        );
        MATRIX_COUNT.set(MATRIX_COUNT.get() + 1);
    }

    fn observe(
        case: &'static str,
        route: &'static str,
        run: impl FnOnce() -> Result<()>,
        matrices: usize,
        expected_error: Option<&str>,
    ) {
        assert!(ACTIVE.replace(Some((case, route))).is_none());
        MATRIX_COUNT.set(0);
        println!(r#"DAE_CAPTURE {{"schema":1,"case":"{case}","route":"{route}","event":"begin"}}"#);
        let result = run();
        let count = MATRIX_COUNT.get();
        assert_eq!(ACTIVE.replace(None), Some((case, route)));
        let error = result
            .as_ref()
            .err()
            .map_or_else(|| "null".into(), |e| quote(e));
        println!(
            r#"DAE_CAPTURE {{"schema":1,"case":"{case}","route":"{route}","event":"result","ok":{},"error":{error},"matrix_count":{count}}}"#,
            result.is_ok()
        );
        assert_eq!(count, matrices, "{case}:{route} actual assembly count");
        assert_eq!(
            result.as_ref().err().map(String::as_str),
            expected_error,
            "{case}:{route}"
        );
    }

    fn deck(case: &'static str, text: &str, count: usize, error: Option<&str>) {
        observe(
            case,
            "deck",
            || Physics::parse(text)?.simulate().map(|_| ()),
            count,
            error,
        );
    }

    #[test]
    fn bridge_ab() {
        println!();
        deck("rc_partial", RC_PARTIAL, 4, None);
        deck("rl_partial", RL_PARTIAL, 4, None);
        deck("rlc_partial", RLC_PARTIAL, 4, None);
        deck("ladder32_partial", LADDER32_PARTIAL, 4, None);
        deck("signed_zero", SIGNED_ZERO, 1, None);
        // The decimal parser and linear SI addition canonicalize authored -0.
        // Inject explicit negative prior state into the actual legacy step call to
        // exercise the shared assembler's legacy forcing assignment.
        observe(
            "signed_zero",
            "raw_prior",
            || {
                Circuit::prepare(&Physics::parse(SIGNED_ZERO)?)?
                    .solve(1, 0.125, [-0., -0.])
                    .map(|_| ())
            },
            1,
            None,
        );
        deck(
            "row_scaling_underflow",
            ROW_SCALING_UNDERFLOW,
            1,
            Some(ROW_UNDERFLOW),
        );
        deck(
            "coefficient_underflow",
            COEFFICIENT_UNDERFLOW,
            0,
            Some(COEFFICIENT_UNDERFLOW_ERROR),
        );
    }
}
