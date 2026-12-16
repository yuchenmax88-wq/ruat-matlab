//! One topology-generated affine MNA solve and oriented branch audit.
use super::*;
use crate::Matrix;

#[derive(Clone, Copy)]
struct Storage<'a> {
    tag: &'a str,
    value: f64,
    initial: f64,
}

type Terms = [f64; 3];

struct Link<'a> {
    name: &'a str,
    branch: &'a Branch,
    from: usize,
    to: usize,
    v: Terms,
    constrained_current: Option<Terms>,
}

pub(super) struct Prepared<'a> {
    names: Vec<&'a str>,
    node_basis: Vec<Terms>,
    links: Vec<Link<'a>>,
    cap: Option<Storage<'a>>,
    ind: Option<Storage<'a>>,
}

#[derive(Clone, Copy)]
struct Reading {
    v: f64,
    i: f64,
    p: f64,
}

pub(super) struct Sample {
    v: Vec<f64>,
    branches: Vec<Reading>,
    pub dvc: f64,
    pub dil: f64,
    pub ic: f64,
    pub vl: f64,
    pub delivered: f64,
    pub loss: f64,
    pub kcl: f64,
    pub power_error: f64,
}

fn affine(b: Terms, vc: f64, il: f64) -> Result<f64> {
    finite(
        b[2].mul_add(il, b[1].mul_add(vc, b[0])),
        "affine network response",
    )
}

fn ideal_drop<'a>(
    edges: &[(&'a str, &'a str, f64)],
    from: &'a str,
    to: &str,
) -> Result<Option<f64>> {
    let mut offsets = BTreeMap::from([(from, 0.)]);
    loop {
        let count = offsets.len();
        for &(a, b, v) in edges {
            match (offsets.get(a).copied(), offsets.get(b).copied()) {
                (Some(av), None) => {
                    offsets.insert(b, finite(av - v, "ideal source path")?);
                }
                (None, Some(bv)) => {
                    offsets.insert(a, finite(bv + v, "ideal source path")?);
                }
                _ => (),
            }
        }
        if offsets.len() == count {
            return Ok(offsets.get(to).map(|v| -*v));
        }
    }
}

fn witness(x: f64, y: f64) -> bool {
    (x - y).abs() <= 1e-10 * x.abs().max(y.abs())
}

fn difference(a: Terms, b: Terms) -> Result<Terms> {
    Ok([
        finite(a[0] - b[0], "DC voltage basis")?,
        finite(a[1] - b[1], "capacitor voltage basis")?,
        finite(a[2] - b[2], "inductor voltage basis")?,
    ])
}

impl<'a> Prepared<'a> {
    pub(super) fn new(model: &'a Physics) -> Result<Self> {
        let ground = model
            .ground
            .as_deref()
            .ok_or("P_GROUND missing reference")?;
        let ids = model
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i))
            .collect::<BTreeMap<_, _>>();
        let n = ids.len();
        let lookup = |name: &str| ids.get(name).copied().unwrap_or(n);
        let constraints = model
            .branches
            .iter()
            .filter(|(_, b)| {
                matches!(
                    b.device,
                    Element::V(_) | Element::Sine(_) | Element::C { .. }
                )
            })
            .enumerate()
            .map(|(i, (name, _))| (name.as_str(), n + i))
            .collect::<BTreeMap<_, _>>();
        let size = n + constraints.len();
        let mut edges = Vec::with_capacity(SOURCE_LIMIT);
        for (name, b) in &model.branches {
            if let Element::V(v) = b.device {
                if let Some(other) = ideal_drop(&edges, &b.from, &b.to)? {
                    let why = if witness(v, other) {
                        "redundant ideal-source constraint"
                    } else {
                        "conflicting ideal-source constraint"
                    };
                    return Err(format!("P_SOURCE_LOOP {name}: {why}"));
                }
                edges.push((b.from.as_str(), b.to.as_str(), v));
            } else if let Element::Sine(wave) = b.device {
                // This constraint is for detecting capacitors held by the
                // actual t=0 drive, not the separate unit-voltage RHS.
                edges.push((b.from.as_str(), b.to.as_str(), wave.at(0.)?));
            }
        }

        let (mut cap, mut ind) = (None, None);
        let (mut a, mut rhs) = (vec![0.; size * size], vec![0.; size * 3]);
        for (name, b) in &model.branches {
            let ends = [(lookup(&b.from), 1.), (lookup(&b.to), -1.)];
            match b.device {
                Element::R(r) => {
                    let g = finite(r.recip(), "resistor conductance")?;
                    if g == 0. {
                        return Err(format!("P_NUMERIC resistor {name} conductance underflows"));
                    }
                    for (p, s) in ends {
                        for (q, t) in ends {
                            if p < n && q < n {
                                a[p * size + q] += s * t * g;
                            }
                        }
                    }
                }
                Element::V(v) => {
                    let j = constraints[name.as_str()];
                    stamp_voltage(&mut a, size, n, j, ends);
                    rhs[j * 3] = v;
                }
                Element::Sine(_) => {
                    let j = constraints[name.as_str()];
                    stamp_voltage(&mut a, size, n, j, ends);
                    rhs[j * 3] = 1.;
                }
                Element::C { value, initial } => {
                    if let Some(fixed) = ideal_drop(&edges, &b.from, &b.to)? {
                        if !witness(initial, fixed) {
                            return Err(format!(
                                "P_INITIAL {name}: initial capacitor voltage contradicts ideal source path"
                            ));
                        }
                        return Err(format!(
                            "P_CAP_CONSTRAINT {name}: capacitor voltage is fixed by an ideal source path"
                        ));
                    }
                    let j = constraints[name.as_str()];
                    stamp_voltage(&mut a, size, n, j, ends);
                    rhs[j * 3 + 1] = 1.;
                    cap = Some(Storage {
                        tag: name,
                        value,
                        initial,
                    });
                }
                Element::L { value, initial } => {
                    for (p, s) in ends {
                        if p < n {
                            rhs[p * 3 + 2] -= s;
                        }
                    }
                    ind = Some(Storage {
                        tag: name,
                        value,
                        initial,
                    });
                }
            }
        }
        let (rhs_rows, rhs_tail) = rhs.as_chunks_mut::<3>();
        if rhs_rows.len() != size || !rhs_tail.is_empty() {
            return Err("P_MNA invalid affine RHS shape".into());
        }
        for (line, values) in a.chunks_exact_mut(size).zip(rhs_rows) {
            let mut scale = 0_f64;
            for &v in line.iter() {
                scale = scale.max(finite(v.abs(), "MNA coefficient")?);
            }
            if scale == 0. {
                return Err("P_MNA empty network equation".into());
            }
            for x in line {
                *x /= scale;
            }
            for b in values {
                *b = finite(*b / scale, "scaled MNA RHS")?;
            }
        }
        let solved = Matrix::new(size, size, a.clone())?
            .solve(&Matrix::new(size, 3, rhs.clone())?)
            .map_err(|e| {
                format!("P_MNA cannot resolve a unique bounded electrical operating basis: {e}")
            })?;
        let solved = solved.values();
        let (rhs_rows, rhs_tail) = rhs.as_chunks::<3>();
        let (solution_rows, solution_tail) = solved.as_chunks::<3>();
        if rhs_rows.len() != size
            || solution_rows.len() != size
            || !rhs_tail.is_empty()
            || !solution_tail.is_empty()
        {
            return Err("P_MNA invalid affine witness shape".into());
        }
        for (r, y) in a.chunks_exact(size).zip(rhs_rows) {
            for (col, &target) in y.iter().enumerate() {
                let (mut sum, mut scale) = (0., target.abs());
                for (&a, x) in r.iter().zip(solution_rows) {
                    let t = finite(a * x[col], "scaled MNA term")?;
                    sum += t;
                    scale += t.abs();
                }
                if finite(sum - target, "scaled MNA residual")?.abs()
                    > 1e-10 * finite(scale, "MNA residual scale")?
                {
                    return Err("P_MNA affine basis residual exceeds bound".into());
                }
            }
        }
        let at = |i: usize| [solved[i * 3], solved[i * 3 + 1], solved[i * 3 + 2]];
        let mut node_basis = (0..n).map(at).collect::<Vec<_>>();
        node_basis.push([0.; 3]);
        let links = model
            .branches
            .iter()
            .map(|(name, b)| {
                let (p, q) = (lookup(&b.from), lookup(&b.to));
                Ok(Link {
                    name,
                    branch: b,
                    from: p,
                    to: q,
                    v: difference(node_basis[p], node_basis[q])?,
                    constrained_current: constraints.get(name.as_str()).map(|&i| at(i)),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut names = model.nodes.iter().map(String::as_str).collect::<Vec<_>>();
        names.push(ground);
        Ok(Self {
            names,
            node_basis,
            links,
            cap,
            ind,
        })
    }

    pub(super) fn capacitor(&self) -> Option<&str> {
        self.cap.map(|x| x.tag)
    }
    pub(super) fn inductor(&self) -> Option<&str> {
        self.ind.map(|x| x.tag)
    }
    pub(super) fn initial(&self) -> [f64; 2] {
        [
            self.cap.map_or(0., |x| x.initial),
            self.ind.map_or(0., |x| x.initial),
        ]
    }

    pub(super) fn check_steps(&self, grid: &[f64]) -> Result<()> {
        let mut max = 0_f64;
        let root_c = self.cap.map_or(1., |s| s.value.sqrt());
        let root_l = self.ind.map_or(1., |s| s.value.sqrt());
        for line in &self.links {
            match line.branch.device {
                Element::C { value, .. } => {
                    let col = line
                        .constrained_current
                        .ok_or("P_MNA missing capacitor current basis")?;
                    let self_rate = finite(col[1] / value, "capacitor self rate")?;
                    let cross = if self.ind.is_some() {
                        finite(col[2] / root_c / root_l, "scaled capacitor cross rate")?
                    } else {
                        0.
                    };
                    max = max.max(finite(
                        self_rate.abs() + cross.abs(),
                        "capacitor rate bound",
                    )?);
                }
                Element::L { value, .. } => {
                    let self_rate = finite(line.v[2] / value, "inductor self rate")?;
                    let cross = if self.cap.is_some() {
                        finite(line.v[1] / root_l / root_c, "scaled inductor cross rate")?
                    } else {
                        0.
                    };
                    max = max.max(finite(
                        self_rate.abs() + cross.abs(),
                        "inductor rate bound",
                    )?);
                }
                _ => (),
            }
        }
        let h = grid.windows(2).map(|p| p[1] - p[0]).fold(0_f64, f64::max);
        if h * max > 0.1 {
            return Err(
                "P_STEP actual output step exceeds 0.1 of the energy-scaled dynamic row bound"
                    .into(),
            );
        }
        Ok(())
    }

    pub(super) fn stored(&self, vc: f64, il: f64) -> Result<[f64; 2]> {
        let one = |s: Option<Storage<'_>>, v: f64, label: &str| -> Result<f64> {
            let Some(s) = s else {
                return Ok(0.);
            };
            let norm = mul(s.value.sqrt(), v, label)?;
            let energy = mul(0.5 * norm, norm, label)?;
            if energy == 0. && v != 0. {
                return Err(format!("P_NUMERIC {label} underflows"));
            }
            Ok(energy)
        };
        Ok([
            one(self.cap, vc, "capacitor stored energy")?,
            one(self.ind, il, "inductor stored energy")?,
        ])
    }

    pub(super) fn at(&self, vc: f64, il: f64) -> Result<Sample> {
        self.evaluate(vc, il, None)
    }

    pub(super) fn at_sinusoid(&self, vc: f64, il: f64, excitation_v: f64) -> Result<Sample> {
        self.evaluate(vc, il, Some(excitation_v))
    }

    pub(super) fn source_reading(&self, sample: &Sample, name: &str) -> Result<(f64, f64)> {
        self.links
            .iter()
            .zip(&sample.branches)
            .find(|(b, _)| b.name == name)
            .map(|(_, r)| (r.v, r.i))
            .ok_or_else(|| format!("P_MNA missing sinusoidal branch {name}"))
    }

    fn evaluate(&self, vc: f64, il: f64, excitation_v: Option<f64>) -> Result<Sample> {
        let excited = |mut b: Terms| {
            if let Some(drive) = excitation_v {
                b[0] = finite(b[0] * drive, "sinusoidal source response")?;
            }
            affine(b, vc, il)
        };
        let v = self
            .node_basis
            .iter()
            .map(|&b| excited(b))
            .collect::<Result<Vec<_>>>()?;
        let mut balances = vec![(0., 0.); v.len()];
        let mut readings = Vec::with_capacity(self.links.len());
        let (mut delivered, mut loss, mut power, mut power_scale, mut ic, mut vl) =
            (0., 0., 0., 0., 0., 0.);
        for b in &self.links {
            let dv = finite(v[b.from] - v[b.to], "oriented branch voltage")?;
            let branch_i = || {
                excited(
                    b.constrained_current
                        .ok_or("P_MNA missing ideal branch current basis")?,
                )
            };
            let current = match b.branch.device {
                Element::R(r) => {
                    let i = finite(dv / r, "oriented resistor current")?;
                    if dv != 0. && i == 0. {
                        return Err(format!("P_NUMERIC resistor {} current underflows", b.name));
                    }
                    i
                }
                Element::V(command) => {
                    check_drop(b.name, dv, command, v[b.from], v[b.to])?;
                    branch_i()?
                }
                Element::Sine(_) => {
                    let drive =
                        excitation_v.ok_or("P_MNA missing sinusoidal source at actual time")?;
                    check_drop(b.name, dv, drive, v[b.from], v[b.to])?;
                    branch_i()?
                }
                Element::C { .. } => {
                    check_drop(b.name, dv, vc, v[b.from], v[b.to])?;
                    ic = branch_i()?;
                    ic
                }
                Element::L { .. } => {
                    vl = dv;
                    il
                }
            };
            let watts = mul(dv, current, "oriented branch power")?;
            for (node, sign) in [(b.from, 1.), (b.to, -1.)] {
                balances[node].0 += sign * current;
                balances[node].1 += current.abs();
            }
            power += watts;
            power_scale += watts.abs();
            match b.branch.device {
                Element::V(_) | Element::Sine(_) => delivered -= watts,
                Element::R(r) if excitation_v.is_some() => {
                    loss += mul(mul(r, current, "resistor RI")?, current, "resistor RI^2")?;
                }
                Element::R(_) => loss += watts,
                _ => (),
            }
            readings.push(Reading {
                v: dv,
                i: current,
                p: watts,
            });
        }
        let mut kcl = 0_f64;
        for (i, (sum, scale)) in balances.into_iter().enumerate() {
            let err = finite(sum, "KCL")?.abs();
            if err > 1e-14 + 1e-9 * finite(scale, "KCL scale")? {
                return Err(format!("P_MNA KCL residual at {}", self.names[i]));
            }
            kcl = kcl.max(err);
        }
        let power_error = finite(power, "power balance")?.abs();
        if power_error > 1e-14 + 1e-9 * finite(power_scale, "power residual scale")? {
            return Err("P_MNA signed branch power does not balance".into());
        }
        let dvc = self.cap.map_or(0., |s| ic / s.value);
        let dil = self.ind.map_or(0., |s| vl / s.value);
        Ok(Sample {
            v,
            branches: readings,
            ic,
            vl,
            kcl,
            power_error,
            dvc: finite(dvc, "capacitance derivative")?,
            dil: finite(dil, "inductance derivative")?,
            delivered: finite(delivered, "source delivery")?,
            loss: finite(loss, "resistor loss")?,
        })
    }

    fn audit_nodes(&self) -> Vec<(usize, &str)> {
        let mut names = self.names.iter().copied().enumerate().collect::<Vec<_>>();
        names.sort_unstable_by_key(|(_, label)| *label);
        names
    }

    pub(super) fn append_audit(&self, out: &mut String, time: f64, s: &Sample) -> Result<()> {
        for (i, name) in self.audit_nodes() {
            let _ = writeln!(out, "{time},node,{name},,,{},,", s.v[i]);
        }
        for (link, p) in self.links.iter().zip(&s.branches) {
            let _ = writeln!(
                out,
                "{time},branch,{},{},{},{},{},{}",
                link.name, link.branch.from, link.branch.to, p.v, p.i, p.p
            );
        }
        if out.len() > AUDIT_BYTES {
            return Err("P_LIMIT electrical audit byte budget exceeded".into());
        }
        Ok(())
    }

    pub(super) fn final_json(&self, s: &Sample) -> (String, String) {
        let nodes = self
            .audit_nodes()
            .into_iter()
            .map(|(i, n)| format!("{}:{}", quote(n), s.v[i]))
            .collect::<Vec<_>>()
            .join(",");
        let branches = self
            .links
            .iter()
            .zip(&s.branches)
            .map(|(b, p)| {
                format!(
                    r#"{}:{{"a":{},"b":{},"voltage_v":{},"current_a":{},"power_w":{}}}"#,
                    quote(b.name),
                    quote(&b.branch.from),
                    quote(&b.branch.to),
                    p.v,
                    p.i,
                    p.p
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        (nodes, branches)
    }
}

fn stamp_voltage(a: &mut [f64], size: usize, n: usize, j: usize, ends: [(usize, f64); 2]) {
    for (p, s) in ends {
        if p < n {
            a[p * size + j] += s;
            a[j * size + p] += s;
        }
    }
}

fn check_drop(name: &str, actual: f64, required: f64, a: f64, b: f64) -> Result<()> {
    if finite(actual - required, "oriented voltage constraint residual")?.abs()
        > 1e-14 + 1e-10 * a.abs().max(b.abs()).max(required.abs())
    {
        return Err(format!("P_MNA inconsistent voltage constraint {name}"));
    }
    Ok(())
}
