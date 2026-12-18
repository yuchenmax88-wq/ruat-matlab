//! Passive DC after exact ideal-voltage forest contraction. Only the grounded
//! quotient Laplacian is sent to CG; original terminal variables are audited.
use super::{
    AUDIT_BYTES, AUDIT_ROWS, PhysicsRun, Result, Trace, Waveforms, finite, grid, mul, name,
    positive, quote, si,
};
use crate::{CsrMatrix, Matrix, limits::LINEAR_WORK};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

const NODE_CAP: usize = 1024;
const BRANCH_CAP: usize = 2048;
const SOURCE_CAP: usize = 64;
const SAMPLE_CAP: usize = 256;
const AUXILIARY_CAP: usize = 256;
const FULL_TOPOLOGY: &str = "sparse full MNA admits only fixed resistors, independent DC voltage sources, current sensors and CCVS devices";
const CG_CAP: usize = 4096;
// Ground recovery can sum coherent small quotient residuals. Target a tighter
// solve, then still certify all original physical rows without relaxation.
const CG_RTOL: f64 = 1e-14;
// This target is relative to the tiny physical correction RHS only.
// The landed original A,b residual must still meet CG_RTOL.
const CG_CORRECTION_RTOL: f64 = 1e-12;
const SYNTAX: &str = "P_SYNTAX invalid, repeated or unsupported DC physics statement";
const TOPOLOGY: &str = "sparse DC admits only fixed resistors and independent DC voltage sources";

#[derive(Clone, Copy, Debug)]
enum Device {
    Resistor(f64),
    Voltage(f64),
}

#[derive(Debug)]
struct Branch {
    p: String,
    q: String,
    device: Device,
}

#[derive(Debug)]
pub(in crate::physics) enum AuxiliaryLaw {
    Meter,
    Ccvs { control: String, gain: f64 },
}

#[derive(Debug)]
struct Auxiliary {
    ends: [String; 2],
    law: AuxiliaryLaw,
}

pub(in crate::physics) enum FullLaw<'a> {
    Resistor(f64),
    Independent(f64),
    Auxiliary(&'a AuxiliaryLaw),
}

pub(in crate::physics) struct FullBranch<'a> {
    pub(in crate::physics) label: &'a str,
    pub(in crate::physics) ends: [&'a str; 2],
    pub(in crate::physics) law: FullLaw<'a>,
}

#[derive(Debug, Default)]
pub(super) struct Deck {
    ground: Option<String>,
    timing: Option<(f64, f64)>,
    nodes: BTreeSet<String>,
    branches: BTreeMap<String, Branch>,
    sources: usize,
    auxiliaries: BTreeMap<String, Auxiliary>,
    auxiliary_counts: [usize; 2],
}

impl Deck {
    pub(super) fn parse<'a>(lines: impl Iterator<Item = (usize, &'a str)>) -> Result<Self> {
        // Select the bounded extension only on an actual seven-word CCVS
        // statement. Meter-only and malformed legacy decks keep the old path.
        let lines = lines.collect::<Vec<_>>();
        let full = lines.iter().any(|(_, line)| {
            let mut tokens = line.split_whitespace();
            tokens.next() == Some("current-controlled-voltage") && tokens.count() == 6
        });
        if full {
            return Self::parse_full(lines.into_iter());
        }
        let mut deck = Self::default();
        for (ordinal, line) in lines {
            let words = line.split_whitespace().collect::<Vec<_>>();
            deck.statement(&words)
                .map_err(|e| format!("line {ordinal}: {e}"))?;
        }
        deck.validate()?;
        Ok(deck)
    }

    fn parse_full<'a>(lines: impl Iterator<Item = (usize, &'a str)>) -> Result<Self> {
        let mut deck = Self::default();
        for (ordinal, line) in lines {
            let words = line.split_whitespace().collect::<Vec<_>>();
            deck.full_statement(&words)
                .map_err(|error| format!("line {ordinal}: {error}"))?;
        }
        if let Err(error) = deck.validate() {
            if error
                == "P_SPARSE_DC_TOPOLOGY sparse DC requires at least one positive fixed resistor"
            {
                return Err("P_SPARSE_MNA_TOPOLOGY sparse full MNA requires at least one positive fixed resistor".into());
            }
            return Err(error);
        }
        let ground = deck
            .ground
            .as_deref()
            .ok_or("P_GROUND missing electrical reference")?;
        for (id, extra) in &deck.auxiliaries {
            for node in &extra.ends {
                if node != ground && !deck.nodes.contains(node) {
                    return Err(format!("P_PORT {id}: unknown electrical terminal {node}"));
                }
            }
        }
        for (id, extra) in &deck.auxiliaries {
            if let AuxiliaryLaw::Ccvs { control, .. } = &extra.law
                && !deck
                    .auxiliaries
                    .get(control)
                    .is_some_and(|sense| matches!(sense.law, AuxiliaryLaw::Meter))
            {
                return Err(format!(
                    "P_SPARSE_MNA_REFERENCE {id}: controlling branch must be a named current-sensor"
                ));
            }
        }
        Ok(deck)
    }

    fn full_statement(&mut self, words: &[&str]) -> Result<()> {
        match words {
            ["current-sensor", id, p, q] => self.add_aux(id, p, q, AuxiliaryLaw::Meter),
            ["current-controlled-voltage", id, p, q, control, value, unit] => {
                if *unit != "ohm" {
                    return Err(format!(
                        "P_UNIT {}: use literal ohm for transresistance",
                        name(id)?
                    ));
                }
                self.add_aux(
                    id,
                    p,
                    q,
                    AuxiliaryLaw::Ccvs {
                        control: name(control)?,
                        gain: si(value, unit, "ohm")?,
                    },
                )
            }
            ["capacitor" | "inductor", id, _, _, _, _, _, _]
            | ["voltage-sine", id, _, _, _, _, _, _, _, _, _, _]
            | [
                "voltage-controlled-current" | "voltage-controlled-voltage",
                id,
                _,
                _,
                _,
                _,
                _,
                _,
            ]
            | ["current-controlled-current", id, _, _, _, _, _]
            | ["voltage-sensor", id, _, _]
            | ["switch", id, _, _, _]
            | ["diode", id, _, _, _, _, _, _]
            | ["diode", id, _, _, _, _, _, _, "max-iterations", _] => Err(format!(
                "P_SPARSE_MNA_TOPOLOGY {}: {FULL_TOPOLOGY}",
                name(id)?
            )),
            ["bjt-npn", id, ..] if matches!(words.len(), 13 | 15) => Err(format!(
                "P_SPARSE_MNA_TOPOLOGY {}: {FULL_TOPOLOGY}",
                name(id)?
            )),
            ["resistor" | "voltage", id, _, _, _, _] => {
                if self.auxiliaries.contains_key(*id) {
                    return Err(format!("P_ID duplicate branch {id}"));
                }
                if self.branches.len() + self.auxiliaries.len() == BRANCH_CAP {
                    return Err("P_LIMIT sparse DC permits at most 2048 branches".into());
                }
                self.statement(words)
            }
            _ => self.statement(words),
        }
    }

    fn add_aux(&mut self, id: &str, p: &str, q: &str, law: AuxiliaryLaw) -> Result<()> {
        let id = name(id)?;
        if p == q {
            return Err(format!("P_PORT {id}: identical electrical terminals"));
        }
        let ends = [name(p)?, name(q)?];
        if self.branches.contains_key(&id) || self.auxiliaries.contains_key(&id) {
            return Err(format!("P_ID duplicate branch {id}"));
        }
        if self.branches.len() + self.auxiliaries.len() == BRANCH_CAP {
            return Err("P_LIMIT sparse DC permits at most 2048 branches".into());
        }
        let (index, limit) = match law {
            AuxiliaryLaw::Meter => (
                0,
                "P_LIMIT sparse full MNA permits at most 256 current sensors",
            ),
            AuxiliaryLaw::Ccvs { .. } => (
                1,
                "P_LIMIT sparse full MNA permits at most 256 CCVS devices",
            ),
        };
        if self.auxiliary_counts[index] == AUXILIARY_CAP {
            return Err(limit.into());
        }
        self.auxiliary_counts[index] += 1;
        self.auxiliaries.insert(id, Auxiliary { ends, law });
        Ok(())
    }

    pub(in crate::physics) fn full_nodes(&self) -> &BTreeSet<String> {
        &self.nodes
    }

    pub(in crate::physics) fn full_branches(&self) -> Vec<FullBranch<'_>> {
        let mut branches = self
            .branches
            .iter()
            .map(|(label, branch)| FullBranch {
                label,
                ends: [&branch.p, &branch.q],
                law: match branch.device {
                    Device::Resistor(r) => FullLaw::Resistor(r),
                    Device::Voltage(v) => FullLaw::Independent(v),
                },
            })
            .chain(self.auxiliaries.iter().map(|(label, b)| FullBranch {
                label,
                ends: b.ends.each_ref().map(String::as_str),
                law: FullLaw::Auxiliary(&b.law),
            }))
            .collect::<Vec<_>>();
        branches.sort_unstable_by_key(|branch| branch.label);
        branches
    }

    fn statement(&mut self, words: &[&str]) -> Result<()> {
        match words {
            ["time", step, su, end, eu] if self.timing.is_none() => {
                let h = si(step, su, "s")?;
                let t = si(end, eu, "s")?;
                if h <= 0. || t < 0. {
                    return Err("P_TIME positive step and nonnegative end required".into());
                }
                self.timing = Some((h, t));
            }
            ["ground", node] if self.ground.is_none() => self.ground = Some(name(node)?),
            ["node", node] => {
                let node = name(node)?;
                if self.nodes.contains(&node) {
                    return Err(format!("P_ID duplicate node {node}"));
                }
                if self.nodes.len() == NODE_CAP {
                    return Err("P_LIMIT sparse DC permits at most 1024 non-reference nodes".into());
                }
                self.nodes.insert(node);
            }
            [kind @ ("resistor" | "voltage"), id, p, q, value, unit] => {
                let device = if *kind == "resistor" {
                    Device::Resistor(positive(value, unit, "ohm")?)
                } else {
                    Device::Voltage(si(value, unit, "V")?)
                };
                self.add_branch(id, p, q, device)?;
            }
            ["capacitor" | "inductor", id, _, _, _, _, _, _]
            | ["voltage-sine", id, _, _, _, _, _, _, _, _, _, _]
            | [
                "voltage-controlled-current" | "voltage-controlled-voltage",
                id,
                _,
                _,
                _,
                _,
                _,
                _,
            ]
            | [
                "current-controlled-current" | "current-controlled-voltage",
                id,
                _,
                _,
                _,
                _,
                _,
            ]
            | ["voltage-sensor" | "current-sensor", id, _, _]
            | ["switch", id, _, _, _]
            | ["diode", id, _, _, _, _, _, _]
            | ["diode", id, _, _, _, _, _, _, "max-iterations", _] => {
                return Err(format!("P_SPARSE_DC_TOPOLOGY {}: {TOPOLOGY}", name(id)?));
            }
            _ => return Err(SYNTAX.into()),
        }
        Ok(())
    }

    fn add_branch(&mut self, id: &str, p: &str, q: &str, device: Device) -> Result<()> {
        let id = name(id)?;
        if p == q {
            return Err(format!("P_PORT {id}: identical electrical terminals"));
        }
        let p = name(p)?;
        let q = name(q)?;
        if self.branches.contains_key(&id) {
            return Err(format!("P_ID duplicate branch {id}"));
        }
        if self.branches.len() == BRANCH_CAP {
            return Err("P_LIMIT sparse DC permits at most 2048 branches".into());
        }
        if matches!(device, Device::Voltage(_)) {
            if self.sources == SOURCE_CAP {
                return Err(
                    "P_LIMIT sparse DC permits at most 64 independent DC voltage sources".into(),
                );
            }
            self.sources += 1;
        }
        self.branches.insert(id, Branch { p, q, device });
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        let ground = self
            .ground
            .as_deref()
            .ok_or("P_GROUND missing electrical reference")?;
        if self.timing.is_none() {
            return Err("P_TIME missing time declaration".into());
        }
        if self.nodes.is_empty() {
            return Err("P_LIMIT need at least one non-reference node".into());
        }
        if self.nodes.contains(ground) {
            return Err(format!("P_ID ground {ground} is also declared as a node"));
        }
        for (id, b) in &self.branches {
            for terminal in [&b.p, &b.q] {
                if terminal != ground && !self.nodes.contains(terminal) {
                    return Err(format!(
                        "P_PORT {id}: unknown electrical terminal {terminal}"
                    ));
                }
            }
        }
        if self.branches.len() == self.sources {
            return Err(
                "P_SPARSE_DC_TOPOLOGY sparse DC requires at least one positive fixed resistor"
                    .into(),
            );
        }
        Ok(())
    }

    pub(super) fn run(&self) -> Result<PhysicsRun> {
        let ground = self
            .ground
            .as_deref()
            .ok_or("P_GROUND missing electrical reference")?;
        let (step, end) = self.timing.ok_or("P_TIME missing time declaration")?;
        if !self.auxiliaries.is_empty() {
            return super::stamped_be::sparse_mna::run(self, ground, sample_grid(step, end)?);
        }
        let names = self
            .nodes
            .iter()
            .map(String::as_str)
            .chain([ground])
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let lookup = |node| {
            names
                .binary_search(&node)
                .map_err(|_| format!("P_PORT unknown electrical terminal {node}"))
        };
        let g = lookup(ground)?;
        let links = self
            .branches
            .iter()
            .map(|(id, b)| {
                Ok(Edge {
                    id,
                    p: lookup(b.p.as_str())?,
                    q: lookup(b.q.as_str())?,
                    device: b.device,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let times = sample_grid(step, end)?;
        if times.len().saturating_mul(names.len() + links.len()) > AUDIT_ROWS {
            return Err("P_LIMIT electrical audit row budget exceeded".into());
        }
        let forest = Forest::build(g, &names, &links)?;
        let (levels, solver) = quotient(&forest, &links, self.sources)?;
        let witness = lift(&forest, &links, &names, &levels)?;
        emit(times, &names, &links, &witness, &solver)
    }
}

fn sample_grid(h: f64, end: f64) -> Result<Vec<f64>> {
    let limit = "P_LIMIT sparse DC permits at most 256 output samples";
    // Allow up to one extra prospective interval; the existing grid routine
    // decides representable samples and always retains the authored endpoint.
    if (end / h).ceil() > SAMPLE_CAP as f64 {
        return Err(limit.into());
    }
    let times = grid(h, end)?;
    if times.len() > SAMPLE_CAP {
        return Err(limit.into());
    }
    Ok(times)
}

#[derive(Clone, Copy)]
struct Edge<'a> {
    id: &'a str,
    p: usize,
    q: usize,
    device: Device,
}

#[derive(Clone, Copy)]
struct Neighbor {
    node: usize,
    edge: usize,
    delta: f64,
}

struct Sets(Vec<usize>);

impl Sets {
    fn root(&mut self, mut n: usize) -> usize {
        while n != self.0[n] {
            let parent = self.0[n];
            self.0[n] = self.0[parent];
            n = self.0[n];
        }
        n
    }
}

/// Error-free TwoSum decomposition, with finite guarded intermediates.
/// Use it to separate exactly compatible, detectable inconsistent, and
/// numerically ambiguous cycles; none is solved by assigning a source current.
fn sum_parts(a: f64, b: f64) -> Result<(f64, f64)> {
    let sum = finite(a + b, "ideal voltage cycle sum")?;
    let b_round = finite(sum - a, "ideal voltage cycle split")?;
    let a_round = finite(sum - b_round, "ideal voltage cycle split")?;
    let er = finite(
        (a - a_round) + (b - b_round),
        "ideal voltage cycle roundoff",
    )?;
    Ok((sum, er))
}

fn cycle_reason(adj: &[Vec<Neighbor>], p: usize, q: usize, target: f64) -> Result<&'static str> {
    let mut pending = vec![(p, p, 0., 0.)];
    while let Some((u, prev, v, errors)) = pending.pop() {
        if u == q {
            let (f, e) = sum_parts(v, target)?;
            let errors = finite(errors + e.abs(), "ideal voltage cycle roundoff sum")?;
            return Ok(if f == 0. && errors == 0. {
                "compatible but non-unique ideal voltage-source cycle"
            } else if f.abs() > 2. * errors {
                "inconsistent ideal voltage-source cycle"
            } else {
                "ambiguous ideal voltage-source cycle"
            });
        }
        for &arc in &adj[u] {
            if arc.node != prev {
                let (next, e) = sum_parts(v, arc.delta)?;
                pending.push((
                    arc.node,
                    u,
                    next,
                    finite(errors + e.abs(), "ideal voltage cycle roundoff sum")?,
                ));
            }
        }
    }
    Err("missing ideal voltage cycle path".into())
}

struct Forest {
    groups: usize,
    group: Vec<usize>,
    delta: Vec<f64>,
    order: Vec<usize>,
    parent: Vec<Option<(usize, usize)>>,
}

impl Forest {
    fn build(g: usize, names: &[&str], links: &[Edge<'_>]) -> Result<Self> {
        let n = names.len();
        let mut sets = Sets((0..n).collect());
        let mut adj = vec![Vec::new(); n];
        for (edge, link) in links.iter().enumerate() {
            let Device::Voltage(v) = link.device else {
                continue;
            };
            let (rp, rq) = (sets.root(link.p), sets.root(link.q));
            if rp == rq {
                let cause = cycle_reason(&adj, link.p, link.q, v)
                    .unwrap_or("ambiguous ideal voltage-source cycle");
                return Err(format!("P_SPARSE_DC_RANK {}: {cause}", link.id));
            }
            sets.0[rp.max(rq)] = rp.min(rq);
            adj[link.p].push(Neighbor {
                node: link.q,
                edge,
                delta: -v,
            });
            adj[link.q].push(Neighbor {
                node: link.p,
                edge,
                delta: v,
            });
        }
        let mut f = Self {
            groups: 0,
            group: vec![usize::MAX; n],
            delta: vec![0.; n],
            order: Vec::with_capacity(n),
            parent: vec![None; n],
        };
        // Ground is root of group zero even when it is not the first sorted
        // name. Other roots are the first physical label in their own group.
        for root in [g].into_iter().chain(0..n) {
            if f.group[root] != usize::MAX {
                continue;
            }
            f.group[root] = f.groups;
            let mut pending = vec![root];
            while let Some(u) = pending.pop() {
                f.order.push(u);
                for &arc in &adj[u] {
                    let v = arc.node;
                    if f.group[v] == usize::MAX {
                        f.group[v] = f.groups;
                        f.delta[v] = finite(f.delta[u] + arc.delta, "sparse DC affine voltage")?;
                        f.parent[v] = Some((u, arc.edge));
                        pending.push(v);
                    }
                }
            }
            f.groups += 1;
        }
        f.require_ground_path(g, names, links)?;
        Ok(f)
    }

    fn require_ground_path(&self, g: usize, names: &[&str], links: &[Edge<'_>]) -> Result<()> {
        let mut adj = vec![Vec::new(); self.groups];
        for link in links {
            if matches!(link.device, Device::Resistor(_)) {
                let (a, b) = (self.group[link.p], self.group[link.q]);
                if a != b {
                    adj[a].push(b);
                    adj[b].push(a);
                }
            }
        }
        let mut visited = vec![false; self.groups];
        let mut pending = vec![0];
        visited[0] = true;
        while let Some(a) = pending.pop() {
            for &b in &adj[a] {
                if !visited[b] {
                    visited[b] = true;
                    pending.push(b);
                }
            }
        }
        if visited.contains(&false) {
            let floating = names
                .iter()
                .zip(&self.group)
                .filter_map(|(&name, &c)| (!visited[c]).then_some(name))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "P_FLOATING no positive-resistor path to reference {}: {floating}",
                names[g]
            ));
        }
        Ok(())
    }
}

#[derive(Default)]
struct Solver {
    physical_nodes: usize,
    resistors: usize,
    ideal_voltage_sources: usize,
    affine_groups: usize,
    quotient_unknowns: usize,
    triplet_count: usize,
    csr_nnz: usize,
    csr_storage_bytes: usize,
    cg_invoked: bool,
    iterations: usize,
    max_iterations: usize,
    relative_residual: f64,
}

impl Solver {
    fn json(&self) -> String {
        format!(
            concat!(
                r#"{{"kind":"csr_cg_ideal_forest_quotient","physical_nodes":{},"resistors":{},"ideal_voltage_sources":{},"affine_groups":{},"#,
                r#""quotient_unknowns":{},"triplet_count":{},"csr_nnz":{},"csr_index_bytes":{},"csr_storage_bytes":{},"dense_f64_payload_bytes":{},"#,
                r#""cg_invoked":{},"iterations":{},"max_iterations":{},"relative_residual":{}}}"#
            ),
            self.physical_nodes,
            self.resistors,
            self.ideal_voltage_sources,
            self.affine_groups,
            self.quotient_unknowns,
            self.triplet_count,
            self.csr_nnz,
            size_of::<usize>(),
            self.csr_storage_bytes,
            size_of::<f64>() * self.quotient_unknowns * self.quotient_unknowns,
            self.cg_invoked,
            self.iterations,
            self.max_iterations,
            self.relative_residual
        )
    }
}

fn add(dst: &mut f64, x: f64, label: &str) -> Result<()> {
    *dst = finite(*dst + x, label)?;
    Ok(())
}

fn quotient(f: &Forest, links: &[Edge<'_>], sources: usize) -> Result<(Vec<f64>, Solver)> {
    let n = f.groups - 1;
    let mut solver = Solver {
        physical_nodes: f.group.len(),
        resistors: links.len() - sources,
        ideal_voltage_sources: sources,
        affine_groups: f.groups,
        quotient_unknowns: n,
        ..Solver::default()
    };
    if n == 0 {
        return Ok((vec![0.], solver));
    }
    let mut triplets = Vec::new();
    let mut rhs = vec![0.; n];
    for link in links {
        let Device::Resistor(r) = link.device else {
            continue;
        };
        let (a, b) = (f.group[link.p], f.group[link.q]);
        if a == b {
            // Internal resistor remains physical, but its contributions
            // cancel in the component's net equation.
            continue;
        }
        let g = finite(1. / r, "sparse DC conductance")?;
        if g <= 0. {
            return Err(format!(
                "P_SPARSE_DC_NUMERIC {}: conductance not representable",
                link.id
            ));
        }
        let offset = finite(
            f.delta[link.p] - f.delta[link.q],
            "sparse DC offset difference",
        )?;
        let y = mul(g, offset, "sparse DC affine current")?;
        if a != 0 {
            triplets.push((a - 1, a - 1, g));
            add(&mut rhs[a - 1], -y, "sparse DC RHS")?;
        }
        if b != 0 {
            triplets.push((b - 1, b - 1, g));
            add(&mut rhs[b - 1], y, "sparse DC RHS")?;
        }
        if a != 0 && b != 0 {
            triplets.push((a - 1, b - 1, -g));
            triplets.push((b - 1, a - 1, -g));
        }
    }
    // L = sum(g_e b_e b_e^T). With finite positive cross-edge conductance
    // and the independently established ground paths, only the zero
    // homogeneous vector has zero quadratic form on the quotient.
    let a = CsrMatrix::from_triplets(n, n, &triplets).map_err(|e| format!("P_SPARSE_DC_CG {e}"))?;
    solver.triplet_count = triplets.len();
    solver.csr_nnz = a.nnz();
    solver.csr_storage_bytes = a.storage_bytes();
    solver.max_iterations = CG_CAP.min(LINEAR_WORK / (solver.csr_nnz + 6 * n));
    let b = Matrix::new(n, 1, rhs).map_err(|e| format!("P_SPARSE_DC_CG {e}"))?;
    let cg = a
        .solve_cg(&b, CG_RTOL, solver.max_iterations)
        .map_err(|e| format!("P_SPARSE_DC_CG {e}"))?;
    solver.cg_invoked = true;
    solver.iterations = cg.iterations;
    solver.relative_residual = cg.relative_residual;
    let mut levels = [0.]
        .into_iter()
        .chain(cg.solution.values().iter().copied())
        .collect::<Vec<_>>();
    if b.values().iter().any(|&value| value != 0.) {
        refine(&a, &b, f, links, &mut levels, &mut solver)?;
    }
    Ok((levels, solver))
}

#[derive(Clone, Copy, Default)]
struct CutSum {
    sum: f64,
    tail: f64,
    rounding: f64,
}

impl CutSum {
    fn stamp(&mut self, i: f64, rounding: f64) -> Result<()> {
        let next = finite(self.sum + i, "sparse DC free-cut sum")?;
        let low = if self.sum.abs() >= i.abs() {
            (self.sum - next) + i
        } else {
            (i - next) + self.sum
        };
        add(&mut self.tail, low, "sparse DC free-cut compensation")?;
        add(
            &mut self.rounding,
            rounding,
            "sparse DC free-cut resolution",
        )?;
        self.sum = next;
        Ok(())
    }
}

struct CutResidual {
    current: Vec<f64>,
    norm: f64,
    resolution: f64,
}

fn free_cut(f: &Forest, links: &[Edge<'_>], raw: &Terminals) -> Result<CutResidual> {
    let mut cut = vec![CutSum::default(); f.groups - 1];
    for (edge, &drop) in links.iter().zip(&raw.drops) {
        let Device::Resistor(r) = edge.device else {
            continue;
        };
        let (a, b) = (f.group[edge.p], f.group[edge.q]);
        if a == b {
            // An internal resistor contributes no current across a group cut.
            continue;
        }
        let i = resistor_current(edge, drop, r)?;
        let ra = (f64::EPSILON * raw.voltages[edge.p].abs()) / r;
        let rb = (f64::EPSILON * raw.voltages[edge.q].abs()) / r;
        let rounding = finite(
            ra + rb + f64::EPSILON * i.abs(),
            "sparse DC physical cut resolution",
        )?;
        if a != 0 {
            cut[a - 1].stamp(i, rounding)?;
        }
        if b != 0 {
            cut[b - 1].stamp(-i, rounding)?;
        }
    }
    let mut current = Vec::with_capacity(cut.len());
    let (mut norm, mut resolution) = (0_f64, 0_f64);
    for s in cut {
        let i = finite(s.sum + s.tail, "sparse DC physical free-cut current")?;
        current.push(i);
        norm = norm.hypot(i);
        resolution = resolution.hypot(s.rounding);
    }
    Ok(CutResidual {
        current,
        norm: finite(norm, "sparse DC free-cut norm")?,
        resolution: finite(4. * resolution, "sparse DC free-cut representation floor")?,
    })
}

fn original_residual(a: &CsrMatrix, b: &Matrix, levels: &[f64]) -> Result<f64> {
    let x = Matrix::new(levels.len(), 1, levels.to_vec())
        .map_err(|e| format!("P_SPARSE_DC_CG original residual: {e}"))?;
    let ax = a
        .product(&x)
        .map_err(|e| format!("P_SPARSE_DC_CG original residual: {e}"))?;
    let scale = b.values().iter().map(|x| x.abs()).fold(0., f64::max);
    if scale == 0. {
        return Err("P_SPARSE_DC_CG unexpected zero original RHS in correction".into());
    }
    let bnorm = b
        .values()
        .iter()
        .map(|y| (y / scale) * (y / scale))
        .sum::<f64>()
        .sqrt();
    let abs = ax
        .values()
        .iter()
        .zip(b.values())
        .fold(0_f64, |acc, (x, y)| acc.hypot((x - y) / scale));
    let rel = finite(abs / bnorm, "sparse DC corrected original residual")?;
    if rel > CG_RTOL {
        return Err("P_SPARSE_DC_CG corrected original CSR residual exceeds tolerance".into());
    }
    Ok(rel)
}

fn refine(
    a: &CsrMatrix,
    b: &Matrix,
    f: &Forest,
    links: &[Edge<'_>],
    levels: &mut [f64],
    solver: &mut Solver,
) -> Result<()> {
    // Verify raw ideal voltage drops even before computing the correction;
    // e.g. unlandable small drops on a large common-mode level still refuse.
    let before = free_cut(f, links, &raw_terminals(f, links, levels)?)?;
    if before.norm == 0. {
        return Ok(());
    }
    // The physical free-cut defect rho has Jacobian A for this fixed
    // resistor topology. Solve A*delta = -rho once on the same CSR.
    let available = solver
        .max_iterations
        .checked_sub(solver.iterations)
        .filter(|&n| n != 0)
        .ok_or("P_SPARSE_DC_CG no remaining work for physical residual correction")?;
    let rhs = Matrix::new(
        before.current.len(),
        1,
        before.current.into_iter().map(|i| -i).collect(),
    )
    .map_err(|e| format!("P_SPARSE_DC_CG physical residual correction: {e}"))?;
    let correction = a
        .solve_cg(&rhs, CG_CORRECTION_RTOL, available)
        .map_err(|e| format!("P_SPARSE_DC_CG physical residual correction: {e}"))?;
    for (z, &dz) in levels[1..].iter_mut().zip(correction.solution.values()) {
        add(z, dz, "sparse DC corrected quotient potential")?;
    }
    let after = free_cut(f, links, &raw_terminals(f, links, levels)?)?;
    // This floor distinguishes rounding when comparing the two iterates;
    // it is not an acceptance threshold for any original physical row.
    if after.norm >= before.norm
        && (before.norm > before.resolution || after.norm > after.resolution)
    {
        return Err(
            "P_SPARSE_DC_CG physical residual correction did not improve the free cut".into(),
        );
    }
    solver.iterations += correction.iterations;
    solver.relative_residual = original_residual(a, b, &levels[1..])?;
    Ok(())
}

struct Reading {
    v: f64,
    i: f64,
    power: f64,
}

struct Physical {
    voltages: Vec<f64>,
    readings: Vec<Reading>,
    delivered: f64,
    heat: f64,
    max_kcl: f64,
    max_power: f64,
}

struct Terminals {
    voltages: Vec<f64>,
    drops: Vec<f64>,
}

fn raw_terminals(f: &Forest, links: &[Edge<'_>], levels: &[f64]) -> Result<Terminals> {
    let voltages = f
        .group
        .iter()
        .zip(&f.delta)
        .map(|(&c, &d)| finite(levels[c] + d, "sparse DC lifted node voltage"))
        .collect::<Result<Vec<_>>>()?;
    let drops = links
        .iter()
        .map(|e| finite(voltages[e.p] - voltages[e.q], "sparse DC raw terminal drop"))
        .collect::<Result<Vec<_>>>()?;
    for (e, &drop) in links.iter().zip(&drops) {
        if let Device::Voltage(target) = e.device {
            // Scale only by raw and authored branch drops, not the two
            // node magnitudes. An unrepresentable small drop in a large
            // common-mode voltage must be caught before output.
            let abs = finite((drop - target).abs(), "sparse DC fixed voltage defect")?;
            let scale = finite(drop.abs() + target.abs(), "sparse DC fixed voltage scale")?;
            if abs > 1e-12 + 2e-11 * scale {
                return Err(format!(
                    "P_SPARSE_DC_NUMERIC {}: original fixed voltage cannot be certified from raw terminals",
                    e.id
                ));
            }
        }
    }
    Ok(Terminals { voltages, drops })
}

fn resistor_current(e: &Edge<'_>, drop: f64, r: f64) -> Result<f64> {
    let i = finite(drop / r, "sparse DC resistor current")?;
    if i == 0. && drop != 0. {
        return Err(format!(
            "P_SPARSE_DC_NUMERIC {}: resistor current underflows",
            e.id
        ));
    }
    Ok(i)
}

fn lift(f: &Forest, links: &[Edge<'_>], names: &[&str], levels: &[f64]) -> Result<Physical> {
    // Begin the original full audit from the landed voltages, not the
    // tentative/corrective residual vectors or an adjusted source current.
    let Terminals { voltages: v, drops } = raw_terminals(f, links, levels)?;
    let mut currents = vec![0.; links.len()];
    let mut sums = vec![0.; v.len()];
    for (k, (e, &drop)) in links.iter().zip(&drops).enumerate() {
        if let Device::Resistor(r) = e.device {
            let i = resistor_current(e, drop, r)?;
            currents[k] = i;
            add(&mut sums[e.p], i, "sparse DC resistor KCL")?;
            add(&mut sums[e.q], -i, "sparse DC resistor KCL")?;
        }
    }
    // Each reverse visit reduces a physical ideal-source subtree to its net
    // resistor outflow. Exactly one ideal branch crosses its boundary.
    for &child in f.order.iter().rev() {
        if let Some((parent, k)) = f.parent[child] {
            let subtotal = sums[child];
            currents[k] = if links[k].p == child {
                -subtotal
            } else {
                subtotal
            };
            add(
                &mut sums[parent],
                subtotal,
                "sparse DC ideal subtree current",
            )?;
        }
    }
    // Independent physical scatter including the reference, not reused
    // quotient residual or the source-current reconstruction accumulators.
    let mut kcl = vec![(0., 0.); v.len()];
    let (mut delivered, mut heat, mut passive, mut scale) = (0., 0., 0., 0.);
    let mut readings = Vec::with_capacity(links.len());
    for ((e, &drop), &i) in links.iter().zip(&drops).zip(&currents) {
        for (n, signed) in [(e.p, i), (e.q, -i)] {
            add(&mut kcl[n].0, signed, "sparse DC original KCL")?;
            add(&mut kcl[n].1, i.abs(), "sparse DC original KCL scale")?;
        }
        let power = mul(drop, i, "sparse DC signed branch power")?;
        add(&mut passive, power, "sparse DC passive branch sum")?;
        add(&mut scale, power.abs(), "sparse DC power scale")?;
        match e.device {
            Device::Resistor(r) => {
                let direct = mul(
                    mul(r, i, "sparse DC resistor RI")?,
                    i,
                    "sparse DC resistor RI^2",
                )?;
                add(&mut heat, direct, "sparse DC resistor heat")?;
            }
            Device::Voltage(_) => add(&mut delivered, -power, "sparse DC source delivery")?,
        }
        readings.push(Reading { v: drop, i, power });
    }
    let mut max_kcl = 0_f64;
    for (&node, (sum, abs)) in names.iter().zip(kcl) {
        if sum.abs() > 2e-12 + 2e-10 * abs {
            return Err(format!(
                "P_SPARSE_DC_NUMERIC {node}: original KCL cannot be certified"
            ));
        }
        max_kcl = max_kcl.max(sum.abs());
    }
    let balance = finite(delivered - heat, "sparse DC signed power balance")?;
    let max_power = passive.abs().max(balance.abs());
    if max_power > 2e-11 + 2e-10 * scale {
        return Err(
            "P_SPARSE_DC_NUMERIC original signed branch work and resistor heat do not balance"
                .into(),
        );
    }
    Ok(Physical {
        voltages: v,
        readings,
        delivered,
        heat,
        max_kcl,
        max_power,
    })
}

fn emit(
    times: Vec<f64>,
    names: &[&str],
    links: &[Edge<'_>],
    point: &Physical,
    solver: &Solver,
) -> Result<PhysicsRun> {
    let mut traces = [
        ("P_source_delivered", "W"),
        ("P_resistor", "W"),
        ("P_balance", "W"),
        ("E_source_delivered", "J"),
        ("E_resistor", "J"),
        ("E_balance", "J"),
    ]
    .map(|(name, unit)| Trace {
        name: name.into(),
        unit: unit.into(),
        values: Vec::with_capacity(times.len()),
    });
    let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
    let power_balance = finite(point.delivered - point.heat, "sparse DC power difference")?;
    let (mut e_source, mut e_resistor, mut max_energy) = (0., 0., 0_f64);
    for &t in &times {
        e_source = mul(t, point.delivered, "sparse DC delivered source energy")?;
        e_resistor = mul(t, point.heat, "sparse DC resistor energy")?;
        let defect = finite(e_source - e_resistor, "sparse DC signed energy difference")?;
        let escale = finite(e_source.abs() + e_resistor, "sparse DC energy scale")?;
        if defect.abs() > 2e-11 + 2e-10 * escale {
            return Err("P_ENERGY signed sparse DC ledger did not close".into());
        }
        max_energy = max_energy.max(defect.abs());
        for (trace, v) in traces.iter_mut().zip([
            point.delivered,
            point.heat,
            power_balance,
            e_source,
            e_resistor,
            defect,
        ]) {
            trace.values.push(v);
        }
        for (&node, &v) in names.iter().zip(&point.voltages) {
            let _ = writeln!(audit, "{t},node,{node},,,{v},,");
        }
        for (e, r) in links.iter().zip(&point.readings) {
            let _ = writeln!(
                audit,
                "{t},branch,{},{},{},{},{},{}",
                e.id, names[e.p], names[e.q], r.v, r.i, r.power
            );
        }
        if audit.len() > AUDIT_BYTES {
            return Err("P_LIMIT electrical audit byte budget exceeded".into());
        }
    }
    let nodes = names
        .iter()
        .zip(&point.voltages)
        .map(|(node, v)| format!("{}:{v}", quote(node)))
        .collect::<Vec<_>>()
        .join(",");
    let branches = links
        .iter()
        .zip(&point.readings)
        .map(|(e, r)| {
            format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{},"current_a":{},"power_w":{}}}"#,
                quote(e.id),
                quote(names[e.p]),
                quote(names[e.q]),
                r.v,
                r.i,
                r.power
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        concat!(
            r#"{{"schema":1,"format":"ruat-physics 1","variant":"sparse_dc","status":"unchecked","samples":{},"#,
            r#""capacitor":null,"inductor":null,"initial_energy_j":0,"source_delivered_power_w":{},"resistor_power_w":{},"#,
            r#""max_kcl_a":{},"max_abs_power_balance_w":{},"max_abs_energy_defect_j":{},"final_source_energy_j":{},"final_resistor_energy_j":{},"#,
            r#""final_voltages_v":{{{}}},"final_branches":{{{}}},"solver":{}}}"#
        ),
        times.len(),
        point.delivered,
        point.heat,
        point.max_kcl,
        point.max_power,
        max_energy,
        e_source,
        e_resistor,
        nodes,
        branches,
        solver.json()
    );
    Ok(PhysicsRun {
        waves: Waveforms::new(times, traces.into())?,
        audit,
        json,
    })
}
