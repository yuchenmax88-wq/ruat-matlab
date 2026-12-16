//! Opt-in, bounded index-one RLC backward Euler with unreduced MNA at every point.
use super::{
    AUDIT_BYTES, AUDIT_ROWS, Element, Physics, PhysicsRun, Result, SOURCE_LIMIT, Trace, Waveforms,
    finite, grid, mul, quote,
};
use crate::Matrix;
use std::{collections::BTreeMap, fmt::Write as _};

const MAX_STEPS: usize = 8192;
const MAX_SOLVE_WORK: usize = 100_000_000;
const ABS_ROW: f64 = 2e-13;
const REL_ROW: f64 = 128. * f64::EPSILON;

fn add(x: &mut f64, y: f64, what: &str) -> Result<()> {
    *x = finite(*x + y, what)?;
    Ok(())
}

fn ratio(x: f64, y: f64, what: &str) -> Result<f64> {
    let z = finite(x / y, what)?;
    if z == 0. && x != 0. {
        return Err(format!("P_NUMERIC {what} underflows"));
    }
    Ok(z)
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

fn stamp(a: &mut [f64], n: usize, i: usize, j: usize, v: f64) -> Result<()> {
    add(&mut a[i * n + j], v, "DAE MNA coefficient")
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
    matrix: Vec<f64>,
    forcing: Vec<f64>,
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
        let ground = model
            .ground
            .as_deref()
            .ok_or("P_GROUND missing electrical reference")?;
        let mut ids = model
            .nodes
            .iter()
            .enumerate()
            .map(|(i, name)| (name.as_str(), i))
            .collect::<BTreeMap<_, _>>();
        let n = ids.len();
        ids.insert(ground, n);
        let mut links = Vec::with_capacity(model.branches.len());
        let mut dim = n;
        let (mut cap, mut ind) = (None, None);
        for (label, b) in &model.branches {
            let slot = match b.device {
                Element::R(_) => None,
                Element::V(_) | Element::C { .. } | Element::L { .. } => {
                    let k = dim;
                    dim += 1;
                    Some(k)
                }
                Element::Sine(_) => {
                    return Err(format!(
                        "P_DAE_TOPOLOGY {label}: backward Euler admits only fixed resistors, independent DC sources and capacitor/inductor branches"
                    ));
                }
            };
            match b.device {
                Element::C { .. } => cap = Some(links.len()),
                Element::L { .. } => ind = Some(links.len()),
                _ => (),
            }
            links.push(Link {
                label,
                from: &b.from,
                to: &b.to,
                pins: [ids[b.from.as_str()], ids[b.to.as_str()]],
                element: b.device,
                slot,
            });
        }
        let mut matrix = vec![0.; dim * dim];
        let mut forcing = vec![0.; dim];
        for &link in &links {
            let ports = incidence(link.pins);
            if let Element::R(r) = link.element {
                let g = ratio(1., r, "DAE resistor conductance")?;
                for (i, s) in ports {
                    for (j, t) in ports {
                        if i < n && j < n {
                            stamp(&mut matrix, dim, i, j, s * t * g)?;
                        }
                    }
                }
            } else {
                let slot = link
                    .slot
                    .ok_or("P_DAE_RANK missing physical branch unknown")?;
                for (i, s) in ports {
                    if i < n {
                        stamp(&mut matrix, dim, i, slot, s)?;
                        if !matches!(link.element, Element::L { .. }) {
                            stamp(&mut matrix, dim, slot, i, s)?;
                        }
                    }
                }
                match link.element {
                    Element::V(v) => forcing[slot] = v,
                    Element::C { initial, .. } => forcing[slot] = initial,
                    Element::L { initial, .. } => {
                        matrix[slot * dim + slot] = 1.;
                        forcing[slot] = initial;
                    }
                    _ => return Err("P_DAE_RANK missing physical branch row".into()),
                }
            }
        }
        Ok(Self {
            ids,
            links,
            cap,
            ind,
            n,
            dim,
            matrix,
            forcing,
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
        if ordinal == 0 {
            return Ok([0., 0.]);
        }
        let mut q = [0., 0.];
        for (z, value) in q.iter_mut().zip(self.store_values()) {
            if value != 0. {
                *z = h / value;
                if !z.is_finite() || *z == 0. {
                    return Err(format!(
                        "P_DAE_STEP {ordinal}: non-finite or underflowed storage coefficient"
                    ));
                }
            }
        }
        Ok(q)
    }

    fn value(&self, x: &[f64], i: usize) -> f64 {
        if i == self.n { 0. } else { x[i] }
    }

    fn solve(&self, ordinal: usize, h: f64, previous: [f64; 2]) -> Result<Point> {
        let coeff = self.coefficients(ordinal, h)?;
        let mut physical = self.matrix.clone();
        let mut rhs = self.forcing.clone();
        if ordinal > 0 {
            if let Some(k) = self.cap {
                let column = self.links[k]
                    .slot
                    .ok_or("P_DAE_RANK missing capacitor branch unknown")?;
                stamp(&mut physical, self.dim, column, column, -coeff[0])?;
                rhs[column] = previous[0];
            }
            if let Some(k) = self.ind {
                let link = self.links[k];
                let column = link
                    .slot
                    .ok_or("P_DAE_RANK missing inductor branch unknown")?;
                for (i, polarity) in incidence(link.pins) {
                    if i < self.n {
                        stamp(&mut physical, self.dim, column, i, -polarity * coeff[1])?;
                    }
                }
                rhs[column] = previous[1];
            }
        }
        let mut scaled = physical.clone();
        let mut y = rhs.clone();
        let rank_failure = || {
            if ordinal == 0 {
                "P_DAE_RANK t0: unreduced initial MNA is singular or ill-conditioned".into()
            } else {
                format!(
                    "P_DAE_RANK step {ordinal}: unreduced backward Euler MNA is singular or ill-conditioned"
                )
            }
        };
        for (row, b) in scaled.chunks_exact_mut(self.dim).zip(&mut y) {
            let largest = row.iter().map(|x| x.abs()).fold(0., f64::max);
            if largest == 0. {
                return Err(rank_failure());
            }
            for x in row {
                *x = ratio(*x, largest, "DAE row scaling")?;
            }
            *b = ratio(*b, largest, "DAE right-side scaling")?;
        }
        let solved = Matrix::new(self.dim, self.dim, scaled)?
            .solve(&Matrix::new(self.dim, 1, y)?)
            .map_err(|_| rank_failure())?;
        let x = solved.values();
        if x.len() != self.dim || !x.iter().all(|v| v.is_finite()) {
            return Err(rank_failure());
        }
        for (i, (row, &goal)) in physical.chunks_exact(self.dim).zip(&rhs).enumerate() {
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
