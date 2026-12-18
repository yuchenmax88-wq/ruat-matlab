//! Bounded full, nonsymmetric MNA using the shared physical term plan.
//! An immutable compact original operator supplies the real sparse factor.
//! Row maps and column incidence are sparse throughout; no dense fallback.
use super::{
    AUDIT_ROWS, Arithmetic, Coefficient, Column, Component, DeviceLaw, Frame, Network, Phase,
    Point, Result, Rhs, Row, StampPlan, Terminals, Trace, Unknown, Waveforms, abs_bound, add,
    finite, mul, quote, scatter,
};
use crate::physics::{
    PhysicsRun,
    sparse_dc::{AuxiliaryLaw, Deck, FullLaw},
};
use std::collections::{BTreeMap, BTreeSet};

const COORD_CAP: usize = 1536;
const CSR_NNZ_CAP: usize = 16_384;
const LIVE_CAP: usize = 65_536;
const WORK_CAP: usize = 4_194_304;
const PIVOT_FLOOR: f64 = 1. / 1_099_511_627_776.; // 2^-40
// These limits keep exactness proof residuals normal, not a physics/gain cap.
const EXACT_MIN: f64 = 2.938_735_877_055_719e-39; // 2^-128
const EXACT_MAX: f64 = 3.402_823_669_209_385e38; // 2^128
const STATIC: Frame = Frame {
    ordinal: 0,
    h: 0.,
    previous: [0.; 2],
};
const LIVE_ERROR: &str = "P_LIMIT sparse full MNA live coefficient budget exceeded";
const WORK_ERROR: &str = "P_LIMIT sparse full MNA elimination work budget exceeded";

fn topology(why: &str) -> String {
    format!("P_SPARSE_MNA_TOPOLOGY {why}")
}

fn numeric(why: &str) -> String {
    format!("P_SPARSE_MNA_NUMERIC {why}")
}

fn source_error(why: String) -> String {
    if why.starts_with("P_NUMERIC") {
        numeric(&why)
    } else {
        why
    }
}

fn raw_error(why: String) -> String {
    if why.starts_with("P_SPARSE_MNA_RESIDUAL ") {
        why
    } else {
        format!("P_SPARSE_MNA_RESIDUAL {why}")
    }
}

fn compile<'a>(deck: &'a Deck, ground: &'a str) -> Result<Network<'a>> {
    let terminals = Terminals::from_nodes(deck.full_nodes(), ground);
    let physical = deck.full_branches();
    let mut branch_slots = BTreeMap::new();
    let mut n = terminals.ground.0;
    for b in &physical {
        if !matches!(&b.law, FullLaw::Resistor(_)) {
            branch_slots.insert(b.label, Unknown(n));
            n += 1;
        }
    }
    if n > COORD_CAP {
        return Err("P_LIMIT sparse full MNA permits at most 1536 solver coordinates".into());
    }
    let mut components = Vec::with_capacity(physical.len());
    for b in physical {
        let law = match b.law {
            FullLaw::Resistor(r) => DeviceLaw::Resistor(r),
            FullLaw::Independent(v) => DeviceLaw::FixedVoltage(v),
            FullLaw::Auxiliary(AuxiliaryLaw::Meter) => DeviceLaw::CurrentMeter,
            FullLaw::Auxiliary(AuxiliaryLaw::Ccvs { control, gain }) => {
                let meter = branch_slots.get(control.as_str()).copied().ok_or_else(|| {
                    format!("P_SPARSE_MNA_REFERENCE {}: controlling branch must be a named current-sensor", b.label)
                })?;
                DeviceLaw::Ccvs {
                    meter,
                    transresistance: *gain,
                }
            }
        };
        components.push(Component {
            label: b.label,
            ends: terminals.pair(b.label, b.ends)?,
            law,
            current: branch_slots.get(b.label).copied(),
        });
    }

    // A gauge shift of an island cannot be removed by sensing its current.
    // Only genuine physical output endpoints count in this connectivity walk.
    let mut links = vec![Vec::new(); terminals.names.len()];
    for c in &components {
        let [a, b] = c.ends.0.map(|i| i.0);
        links[a].push(b);
        links[b].push(a);
    }
    let mut visited = vec![false; links.len()];
    let mut queue = vec![terminals.ground.0];
    visited[terminals.ground.0] = true;
    while let Some(from) = queue.pop() {
        for &to in &links[from] {
            if !visited[to] {
                visited[to] = true;
                queue.push(to);
            }
        }
    }
    let floating = terminals
        .ids
        .iter()
        .filter_map(|(&label, &node)| (!visited[node.0]).then_some(label))
        .collect::<Vec<_>>();
    if !floating.is_empty() {
        return Err(format!(
            "P_FLOATING no physical path to reference {ground}: {}",
            floating.join(", ")
        ));
    }

    let mut plan = StampPlan::new(n);
    for &c in &components {
        c.stamp(&terminals, &mut plan, Arithmetic::Mixed)
            .map_err(source_error)?;
    }
    Ok(Network {
        terminals,
        components,
        plan,
        storage: [None; 2],
    })
}

pub(super) fn coordinates(n: &Network<'_>) -> (Vec<String>, Vec<String>) {
    let mut rows = vec![String::new(); n.plan.n];
    let mut columns = vec![String::new(); n.plan.n];
    for (&id, &node) in &n.terminals.ids {
        if let Some(axis) = n.terminals.potential(node) {
            rows[axis.0] = format!("kcl:{id}");
            columns[axis.0] = format!("voltage:{id}");
        }
    }
    for c in &n.components {
        if let Some(axis) = c.current {
            rows[axis.0] = format!("branch:{}", c.label);
            columns[axis.0] = format!("current:{}", c.label);
        }
    }
    (rows, columns)
}

fn exact_window(x: f64) -> bool {
    x == 0. || (EXACT_MIN..=EXACT_MAX).contains(&x.abs())
}

fn exact_product(a: f64, b: f64, product: f64) -> bool {
    (a == 0. || b == 0.) && product == 0.
        || product != 0.
            && [a, b, product].into_iter().all(exact_window)
            && a.mul_add(b, -product) == 0.
}

fn exact_sum(a: f64, b: f64, sum: f64) -> bool {
    if a == 0. || b == 0. {
        return true;
    }
    if ![a, b, sum].into_iter().all(exact_window) {
        return false;
    }
    let tail = sum - a;
    (a - (sum - tail)) + (b - tail) == 0.
}

type SparseRow = BTreeMap<usize, f64>;

pub(super) struct Original {
    offsets: Vec<u32>,
    indices: Vec<u32>,
    values: Vec<f64>,
    rhs: Vec<f64>,
    exact: Vec<bool>,
    stamp_terms: usize,
}

// Nonlinear pilot only. Stamp directly into bounded sparse rows, then compact
// the actual operator before factorization. The existing static route retains
// its own exactness certificate and accumulator untouched.
pub(super) struct DynamicMatrix {
    rows: Vec<SparseRow>,
    pub(super) rhs: Vec<f64>,
    nnz: usize,
    stamp_terms: usize,
}

impl DynamicMatrix {
    pub(super) fn new(n: usize) -> Self {
        Self {
            rows: vec![SparseRow::new(); n],
            rhs: vec![0.; n],
            nnz: 0,
            stamp_terms: 0,
        }
    }

    pub(super) fn coefficient(
        &mut self,
        row: Row,
        column: Column,
        value: f64,
        label: &str,
    ) -> Result<()> {
        if value == 0. {
            return Ok(());
        }
        let slot = &mut self.rows[row.0];
        let old = slot.get(&column.0).copied().unwrap_or(0.);
        let mut out = old;
        add(&mut out, value, label)?;
        self.stamp_terms += 1;
        if out == 0. {
            if slot.remove(&column.0).is_some() {
                self.nnz -= 1;
            }
        } else {
            if old == 0. {
                if self.nnz == CSR_NNZ_CAP {
                    return Err("P_LIMIT sparse Newton original CSR entry budget exceeded".into());
                }
                self.nnz += 1;
            }
            slot.insert(column.0, out);
        }
        Ok(())
    }

    pub(super) fn into_original(self) -> Result<Original> {
        let n = self.rhs.len();
        let mut offsets = Vec::with_capacity(n + 1);
        let mut indices = Vec::with_capacity(self.nnz);
        let mut values = Vec::with_capacity(self.nnz);
        offsets.push(0);
        for row in self.rows {
            for (column, value) in row {
                indices.push(
                    u32::try_from(column)
                        .map_err(|_| numeric("CSR column cannot be represented"))?,
                );
                values.push(value);
            }
            offsets.push(
                u32::try_from(values.len())
                    .map_err(|_| numeric("CSR offset cannot be represented"))?,
            );
        }
        Ok(Original {
            offsets,
            indices,
            values,
            rhs: self.rhs,
            // This is a correction at a trial point, not a physical rank
            // witness. A failed pivot can never certify nonlinear rank here.
            exact: vec![false; n],
            stamp_terms: self.stamp_terms,
        })
    }
}

#[derive(Default)]
pub(super) struct DynamicStats {
    pub(super) solves: usize,
    pub(super) original_nnz_max: usize,
    pub(super) fill_sum: usize,
    pub(super) live_nnz_max: usize,
    pub(super) pivot_sum: usize,
    pub(super) work_sum: usize,
}

impl DynamicStats {
    pub(super) fn solve(
        &mut self,
        matrix: &Original,
        axes: &(Vec<String>, Vec<String>),
    ) -> Result<Vec<f64>> {
        let Solved { x, stats } = matrix.solve(&axes.0, &axes.1)?;
        self.solves += 1;
        self.original_nnz_max = self.original_nnz_max.max(matrix.values.len());
        self.live_nnz_max = self.live_nnz_max.max(stats.peak);
        self.fill_sum = self
            .fill_sum
            .checked_add(stats.inserted)
            .ok_or(WORK_ERROR)?;
        self.pivot_sum = self.pivot_sum.checked_add(stats.pivots).ok_or(WORK_ERROR)?;
        self.work_sum = self.work_sum.checked_add(stats.work).ok_or(WORK_ERROR)?;
        Ok(x)
    }
}

#[cfg(test)]
impl Original {
    pub(super) fn observed(&self) -> (&[u32], &[u32], &[f64], &[f64]) {
        (&self.offsets, &self.indices, &self.values, &self.rhs)
    }
}

impl StampPlan {
    fn sparse_static(&self, network: &Network<'_>) -> Result<Original> {
        if self.diode.is_some() {
            return Err(topology("nonlinear devices have no static full MNA stamp"));
        }
        let mut exact = vec![true; self.n];
        // Mixed resistors already stamped the reciprocal. Certify it against
        // the authored resistance before later using row-elimination rank.
        for component in &network.components {
            if let DeviceLaw::Resistor(r) = component.law {
                let g = 1. / r;
                let witnessed = exact_product(g, r, 1.);
                for (pin, _) in component.ends.oriented() {
                    if let Some(i) = network.terminals.potential(pin) {
                        exact[i.0] &= witnessed;
                    }
                }
            }
        }
        let mut rows = vec![SparseRow::new(); self.n];
        let mut rhs = vec![0.; self.n];
        let (mut nnz, mut stamp_terms) = (0, 0);
        // Exact common Coefficient/Rhs evaluator and component term order,
        // only the accumulation sink is different from the dense route.
        for &(row, column, term, when) in &self.matrix {
            if !matches!(when, Phase::Both) || !matches!(term, Coefficient::Fixed(_)) {
                return Err(topology("non-static matrix term"));
            }
            let value = term.at(STATIC, None).map_err(source_error)?;
            if value == 0. {
                continue;
            }
            stamp_terms += 1;
            let col = column.0;
            let slot = &mut rows[row.0];
            let old = slot.get(&col).copied().unwrap_or(0.);
            let sum = finite(old + value, "sparse full MNA unscaled coefficient")
                .map_err(source_error)?;
            exact[row.0] &= exact_sum(old, value, sum);
            if sum == 0. {
                if slot.remove(&col).is_some() {
                    nnz -= 1;
                }
            } else {
                if old == 0. {
                    if nnz == CSR_NNZ_CAP {
                        return Err(
                            "P_LIMIT sparse full MNA original CSR entry budget exceeded".into()
                        );
                    }
                    nnz += 1;
                }
                slot.insert(col, sum);
            }
        }
        for &(row, term, when) in &self.forcing {
            if !matches!(when, Phase::Both) || !matches!(term, Rhs::Fixed(_)) {
                return Err(topology("non-static forcing term"));
            }
            let v = term.at(STATIC);
            let old = rhs[row.0];
            let sum = finite(old + v, "sparse full MNA forcing").map_err(source_error)?;
            exact[row.0] &= exact_sum(old, v, sum);
            rhs[row.0] = sum;
        }
        if nnz + nnz > LIVE_CAP {
            return Err(LIVE_ERROR.into());
        }
        let mut offsets = Vec::with_capacity(self.n + 1);
        let mut indices = Vec::with_capacity(nnz);
        let mut values = Vec::with_capacity(nnz);
        offsets.push(0);
        for row in rows {
            for (col, v) in row {
                indices.push(
                    u32::try_from(col).map_err(|_| numeric("CSR column cannot be represented"))?,
                );
                values.push(v);
            }
            offsets.push(
                u32::try_from(values.len())
                    .map_err(|_| numeric("CSR offset cannot be represented"))?,
            );
        }
        Ok(Original {
            offsets,
            indices,
            values,
            rhs,
            exact,
            stamp_terms,
        })
    }
}

#[derive(Default)]
struct FactorStats {
    work: usize,
    live: usize,
    peak: usize,
    inserted: usize,
    reorders: usize,
    pivots: usize,
    min_pivot: f64,
}

impl FactorStats {
    fn charge(&mut self, ops: usize) -> Result<()> {
        self.work = self.work.checked_add(ops).ok_or(WORK_ERROR)?;
        if self.work > WORK_CAP {
            return Err(WORK_ERROR.into());
        }
        Ok(())
    }
    fn inserted(&mut self) -> Result<()> {
        if self.live == LIVE_CAP {
            return Err(LIVE_ERROR.into());
        }
        self.live += 1;
        self.inserted += 1;
        self.peak = self.peak.max(self.live);
        Ok(())
    }
}

struct Factor {
    rows: Vec<SparseRow>,
    incidence: Vec<BTreeSet<usize>>,
    rhs: Vec<f64>,
    exact: Vec<bool>,
    stats: FactorStats,
}

fn pow_two_scale(m: f64) -> f64 {
    if m == 0. {
        1.
    } else {
        f64::from_bits(((m.to_bits() >> 52) & 0x7ff).max(1) << 52)
    }
}

fn safe_div(value: f64, divisor: f64) -> Result<f64> {
    let out = finite(value / divisor, "sparse factor quotient").map_err(source_error)?;
    if out == 0. && value != 0. {
        return Err(numeric("nonzero factor quotient underflows"));
    }
    Ok(out)
}

fn row_max(row: &SparseRow) -> f64 {
    row.values().fold(0.0_f64, |a, b| a.max(b.abs()))
}

impl Factor {
    fn from_original(input: &Original) -> Result<Self> {
        let n = input.rhs.len();
        let mut rows = Vec::with_capacity(n);
        let mut incidence = vec![BTreeSet::new(); n];
        let mut rhs = Vec::with_capacity(n);
        let mut exact = input.exact.clone();
        let live = 2 * input.values.len();
        let mut stats = FactorStats {
            live,
            peak: live,
            min_pivot: f64::INFINITY,
            ..FactorStats::default()
        };
        if live > LIVE_CAP {
            return Err(LIVE_ERROR.into());
        }
        for (i, (&forcing, offsets)) in input.rhs.iter().zip(input.offsets.windows(2)).enumerate() {
            let [a, b] = [offsets[0] as usize, offsets[1] as usize];
            stats.charge(2 * (b - a) + 1)?;
            let max = input.values[a..b]
                .iter()
                .fold(0.0_f64, |m, v| m.max(v.abs()));
            let scale = pow_two_scale(max);
            let scaled_rhs = safe_div(forcing, scale)?;
            exact[i] &= exact_product(scaled_rhs, scale, forcing);
            rhs.push(scaled_rhs);
            let mut row = SparseRow::new();
            for (&c, &value) in input.indices[a..b].iter().zip(&input.values[a..b]) {
                let c = c as usize;
                let scaled = safe_div(value, scale)?;
                exact[i] &= exact_product(scaled, scale, value);
                incidence[c].insert(i);
                row.insert(c, scaled);
            }
            rows.push(row);
        }
        Ok(Self {
            rows,
            incidence,
            rhs,
            exact,
            stats,
        })
    }

    fn choose(&mut self, column: usize, axis: &str) -> Result<Option<usize>> {
        let candidates = &self.incidence[column];
        if candidates.is_empty() {
            return Ok(None);
        }
        self.stats.charge(candidates.len())?;
        let most = candidates
            .iter()
            .fold(0.0_f64, |m, &r| m.max(self.rows[r][&column].abs()));
        let mut best: Option<(usize, f64, usize)> = None;
        for &r in candidates {
            let row = &self.rows[r];
            // Same column, row swaps only. Never choose a fill-reducing
            // pivot at the cost of a dangerously large multiplier.
            let p = row[&column].abs();
            if p < 0.5 * most {
                continue;
            }
            self.stats.charge(row.len() + 1)?;
            if p < PIVOT_FLOOR * row_max(row).max(1.) {
                continue;
            }
            let c = (row.len(), p, r);
            if best.is_none_or(|old| {
                c.0 < old.0 || c.0 == old.0 && (c.1 > old.1 || c.1 == old.1 && c.2 < old.2)
            }) {
                best = Some(c);
            }
        }
        best.map(|(_, _, r)| Some(r))
            .ok_or_else(|| format!("P_SPARSE_MNA_PIVOT {axis}: unsafe numerical pivot"))
    }

    fn eliminate(&mut self, axis: usize, p: usize) -> Result<()> {
        // Move ownership temporarily to visit the canonical coefficient
        // order; no temporary numerical copy needs to be excluded from peak.
        let pivot = std::mem::take(&mut self.rows[p]);
        let value = pivot[&axis];
        let prhs = self.rhs[p];
        let pexact = self.exact[p];
        for &j in pivot.keys() {
            self.incidence[j].remove(&p);
        }
        let affected = self.incidence[axis].iter().copied().collect::<Vec<_>>();
        self.stats.charge(pivot.len() + affected.len())?;
        for r in affected {
            let raw = self.rows[r]
                .remove(&axis)
                .ok_or_else(|| numeric("active pivot incidence disagrees with sparse row"))?;
            self.incidence[axis].remove(&r);
            self.stats.live -= 1;
            let factor = safe_div(raw, value)?;
            self.exact[r] &= pexact && exact_product(factor, value, raw);
            self.stats.charge(pivot.len() + 1)?;
            for (&column, &coefficient) in pivot.range((axis + 1)..) {
                let change = mul(-factor, coefficient, "sparse full MNA factor term")
                    .map_err(source_error)?;
                let old = self.rows[r].get(&column).copied().unwrap_or(0.);
                let sum = finite(old + change, "sparse full MNA eliminated coefficient")
                    .map_err(source_error)?;
                self.exact[r] &=
                    exact_product(-factor, coefficient, change) && exact_sum(old, change, sum);
                if sum == 0. {
                    // No magnitude threshold: only actual numerical zero
                    // removes a nonpivot structural slot.
                    if old != 0. {
                        self.rows[r].remove(&column);
                        self.incidence[column].remove(&r);
                        self.stats.live -= 1;
                    }
                } else {
                    if old == 0. {
                        self.stats.inserted()?;
                        self.incidence[column].insert(r);
                    }
                    self.rows[r].insert(column, sum);
                }
            }
            let change =
                mul(-factor, prhs, "sparse full MNA factor RHS term").map_err(source_error)?;
            let old = self.rhs[r];
            let sum = finite(old + change, "sparse full MNA factored RHS").map_err(source_error)?;
            self.exact[r] &= exact_product(-factor, prhs, change) && exact_sum(old, change, sum);
            self.rhs[r] = sum;
        }
        self.stats.pivots += 1;
        self.stats.min_pivot = self.stats.min_pivot.min(value.abs());
        self.rows[p] = pivot;
        Ok(())
    }
}

struct Solved {
    x: Vec<f64>,
    stats: FactorStats,
}

impl Original {
    fn solve(&self, row_labels: &[String], columns: &[String]) -> Result<Solved> {
        #[cfg(test)]
        capture::unscaled(self, row_labels, columns);
        #[cfg(not(test))]
        let _ = row_labels;
        let n = self.rhs.len();
        let mut f = Factor::from_original(self)?;
        let mut live_rows = (0..n).collect::<BTreeSet<_>>();
        let mut ordered = vec![None; n];
        #[cfg(test)]
        let mut pivot_bits = Vec::new();
        for (column, axis) in columns.iter().enumerate() {
            if let Some(p) = f.choose(column, axis)? {
                if live_rows.first().copied() != Some(p) {
                    f.stats.reorders += 1;
                }
                live_rows.remove(&p);
                #[cfg(test)]
                if capture::active() {
                    pivot_bits.push(f.rows[p][&column].to_bits());
                }
                f.eliminate(column, p)?;
                ordered[column] = Some(p);
            }
        }
        if f.stats.pivots != n {
            let missing = ordered
                .iter()
                .position(Option::is_none)
                .ok_or_else(|| numeric("missing rank axis"))?;
            if live_rows
                .iter()
                .any(|&r| f.rows[r].is_empty() && f.exact[r] && f.rhs[r] != 0.)
            {
                return Err("P_SPARSE_MNA_RANK inconsistent exact stamped constraints".into());
            }
            // Exact zero rows alone prove left-null relations. Compatibility
            // also requires the nonzero pivots of that exact transformed system.
            if f.exact.iter().all(|&certified| certified)
                && live_rows
                    .iter()
                    .all(|&r| f.rows[r].is_empty() && f.rhs[r] == 0.)
            {
                return Err(
                    "P_SPARSE_MNA_RANK compatible but non-unique exact stamped constraints".into(),
                );
            }
            return Err(format!(
                "P_SPARSE_MNA_PIVOT {}: rank cannot be certified from finite elimination",
                columns[missing]
            ));
        }
        let mut x = vec![0.; n];
        for (column, pivot) in ordered.iter().enumerate().rev() {
            let pivot = pivot.ok_or_else(|| numeric("missing factored coordinate"))?;
            let row = &f.rows[pivot];
            f.stats.charge(row.len())?;
            let mut v = f.rhs[pivot];
            for (&k, &a) in row.range((column + 1)..) {
                add(
                    &mut v,
                    -mul(a, x[k], "sparse full MNA back-substitution term")
                        .map_err(source_error)?,
                    "sparse full MNA back substitution",
                )
                .map_err(source_error)?;
            }
            x[column] = safe_div(v, row[&column])?;
        }
        #[cfg(test)]
        capture::factored(&ordered, &pivot_bits, &f.stats);
        Ok(Solved { x, stats: f.stats })
    }
}

const TRACES: [(&str, &str); 8] = [
    ("P_source_delivered", "W"),
    ("P_controlled_delivered", "W"),
    ("P_resistor", "W"),
    ("P_balance", "W"),
    ("E_source_delivered", "J"),
    ("E_controlled_delivered", "J"),
    ("E_resistor", "J"),
    ("E_balance", "J"),
];

#[derive(Default)]
struct Energy {
    source: f64,
    controlled: f64,
    heat: f64,
    max_defect: f64,
}

struct RunStats<'a> {
    samples: usize,
    c: &'a Original,
    factor: &'a FactorStats,
    energy: Energy,
    power: f64,
}

pub(in crate::physics) fn run(deck: &Deck, ground: &str, times: Vec<f64>) -> Result<PhysicsRun> {
    let n = compile(deck, ground)?;
    let rows = times
        .len()
        .checked_mul(n.terminals.names.len() + n.components.len())
        .ok_or("P_LIMIT electrical audit row budget exceeded")?;
    if rows > AUDIT_ROWS {
        return Err("P_LIMIT electrical audit row budget exceeded".into());
    }
    let c = n.plan.sparse_static(&n)?;
    let (rows, columns) = coordinates(&n);
    let Solved { x, stats } = c.solve(&rows, &columns)?;

    // No scaled/factor row is accepted as a physical witness. Re-read
    // original ordered stamp laws, then independently scatter terminal
    // currents (including GND), actual drops, signed VI and direct RI².
    n.plan.recertify(STATIC, &x).map_err(raw_error)?;
    let point = n.audit(x, STATIC).map_err(raw_error)?;
    for (device, original) in n.components.iter().zip(&point.branches) {
        if matches!(device.law, DeviceLaw::Resistor(_))
            && original.voltage != 0.
            && original.current == 0.
        {
            return Err(format!(
                "P_SPARSE_MNA_RESIDUAL {}: original resistor current underflows",
                device.label
            ));
        }
    }
    let p = [point.p_fixed, point.p_controlled, point.p_heat];
    let mut power_row = (0., 0.);
    for signed in [p[0], p[1], -p[2]] {
        scatter(&mut power_row, signed).map_err(raw_error)?;
    }
    if !abs_bound(power_row.0, power_row.1).map_err(raw_error)? {
        return Err("P_SPARSE_MNA_RESIDUAL original signed source delivery and direct resistor heat do not balance".into());
    }
    let power = point.defects.power.max(power_row.0.abs());
    let mut traces = TRACES.map(|(name, unit)| Trace {
        name: name.to_owned(),
        unit: unit.to_owned(),
        values: Vec::with_capacity(times.len()),
    });
    let mut audit = String::from("time_s,kind,label,from,to,voltage_V,current_A,power_W\n");
    let mut energy = Energy::default();
    for &t in &times {
        energy.source = mul(t, p[0], "sparse full MNA fixed voltage work").map_err(raw_error)?;
        energy.controlled = mul(t, p[1], "sparse full MNA CCVS work").map_err(raw_error)?;
        energy.heat = mul(t, p[2], "sparse full MNA resistor energy").map_err(raw_error)?;
        let mut ledger = (0., 0.);
        for signed in [energy.source, energy.controlled, -energy.heat] {
            scatter(&mut ledger, signed).map_err(raw_error)?;
        }
        if !abs_bound(ledger.0, ledger.1).map_err(raw_error)? {
            return Err(
                "P_SPARSE_MNA_RESIDUAL original signed static energy ledger does not balance"
                    .into(),
            );
        }
        energy.max_defect = energy.max_defect.max(ledger.0.abs());
        for (trace, v) in traces.iter_mut().zip([
            p[0],
            p[1],
            p[2],
            power_row.0,
            energy.source,
            energy.controlled,
            energy.heat,
            ledger.0,
        ]) {
            trace.values.push(v);
        }
        n.append_audit(&mut audit, t, &point)?;
    }
    let report = json(
        &n,
        &point,
        RunStats {
            samples: times.len(),
            c: &c,
            factor: &stats,
            energy,
            power,
        },
    )?;
    Ok(PhysicsRun {
        waves: Waveforms::new(times, Vec::from(traces))?,
        audit,
        json: report,
    })
}

fn json(n: &Network<'_>, point: &Point, s: RunStats<'_>) -> Result<String> {
    let nodes = n
        .terminals
        .ids
        .iter()
        .map(|(&name, &id)| format!("{}:{:.24e}", quote(name), n.terminals.value(&point.x, id)))
        .collect::<Vec<_>>()
        .join(",");
    let branches = n
        .components
        .iter()
        .zip(&point.branches)
        .map(|(c, r)| {
            let [p, q] = c.ends.0.map(|i| n.terminals.label(i));
            format!(
                r#"{}:{{"a":{},"b":{},"voltage_v":{:.24e},"current_a":{:.24e},"power_w":{:.24e}}}"#,
                quote(c.label),
                quote(p),
                quote(q),
                r.voltage,
                r.current,
                r.power
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let mut controls = Vec::new();
    let mut sensors = Vec::new();
    let index = n
        .components
        .iter()
        .filter_map(|c| c.current.map(|i| (i.0, c)))
        .collect::<BTreeMap<_, _>>();
    for c in &n.components {
        match c.law {
            DeviceLaw::CurrentMeter => {
                let [p, q] = c.ends.0.map(|i| n.terminals.label(i));
                sensors.push(format!(
                    r#"{}:{{"kind":"current","from":{},"to":{},"unit":"A","value":{:.24e}}}"#,
                    quote(c.label),
                    quote(p),
                    quote(q),
                    point.x[c.auxiliary()?.0]
                ));
            }
            DeviceLaw::Ccvs {
                meter,
                transresistance,
            } => {
                let probe = index
                    .get(&meter.0)
                    .ok_or_else(|| numeric("missing solved meter metadata axis"))?;
                let [p, q] = probe.ends.0.map(|i| n.terminals.label(i));
                controls.push(format!(
                    r#"{}:{{"kind":"ccvs","control_sensor":{},"control_from":{},"control_to":{},"gain":{transresistance},"gain_unit":"ohm"}}"#,
                    quote(c.label), quote(probe.label), quote(p), quote(q)
                ));
            }
            _ => (),
        }
    }
    let f = s.factor;
    let nnz = s.c.values.len();
    let logical_bytes = s.c.offsets.len() * 4 + nnz * 12;
    Ok(format!(
        concat!(
            r#"{{"schema":1,"format":"ruat-physics 1","variant":"sparse_full_mna_dc","status":"unchecked","samples":{},"#,
            r#""solver":{{"kind":"terminal_sparse_pivoted_mna","coordinates":{},"voltage_unknowns":{},"branch_current_unknowns":{},"#,
            r#""unscaled_nnz":{},"input_stamp_terms":{},"csr_index_bytes":4,"csr_scalar_bytes":8,"csr_logical_bytes":{},"#,
            r#""fill_insertions":{},"peak_live_nnz":{},"elimination_work":{},"pivot_reorders":{},"nonzero_pivots":{},"min_abs_scaled_pivot":{},"#,
            r#""max_original_kcl_a":{},"max_original_constraint_v":{},"max_original_power_defect_w":{}}},"#,
            r#""sensors":{{{}}},"controls":{{{}}},"source_delivered_power_w":{},"controlled_delivered_power_w":{},"resistor_power_w":{},"#,
            r#""final_source_energy_j":{},"final_controlled_energy_j":{},"final_resistor_energy_j":{},"max_abs_energy_defect_j":{},"#,
            r#""final_voltages_v":{{{}}},"final_branches":{{{}}}}}"#
        ),
        s.samples,
        n.plan.n,
        n.terminals.ground.0,
        n.plan.n - n.terminals.ground.0,
        nnz,
        s.c.stamp_terms,
        logical_bytes,
        f.inserted,
        f.peak,
        f.work,
        f.reorders,
        f.pivots,
        f.min_pivot,
        point.defects.kcl,
        point.defects.source,
        s.power,
        sensors.join(","),
        controls.join(","),
        point.p_fixed,
        point.p_controlled,
        point.p_heat,
        s.energy.source,
        s.energy.controlled,
        s.energy.heat,
        s.energy.max_defect,
        nodes,
        branches,
    ))
}

#[cfg(test)]
mod capture {
    use super::{FactorStats, Original, PIVOT_FLOOR, quote};
    use crate::physics::Physics;
    use std::{cell::Cell, fmt::Write as _};

    const TINY: &str = "ruat-physics 1
analysis sparse-dc
time .125 s .34375 s
ground GND
node S
node X
node Y
node Z
voltage Drive S GND 1 V
resistor RA S X 2 ohm
current-sensor Meter X Y
resistor RB Y Z 2 ohm
current-controlled-voltage H Z GND Meter 1 ohm
";

    thread_local! {
        static CASE: Cell<Option<&'static str>> = const { Cell::new(None) };
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    fn bits(values: &[f64]) -> String {
        let data = values
            .iter()
            .map(|v| format!(r#""{:016x}""#, v.to_bits()))
            .collect::<Vec<_>>()
            .join(",");
        format!("[{data}]")
    }

    fn labels(values: &[String]) -> String {
        let data = values
            .iter()
            .map(|v| quote(v))
            .collect::<Vec<_>>()
            .join(",");
        format!("[{data}]")
    }

    pub(super) fn unscaled(a: &Original, rows: &[String], cols: &[String]) {
        let Some(case) = CASE.get() else { return };
        assert_eq!(rows.len(), a.rhs.len());
        assert_eq!(cols.len(), a.rhs.len());
        println!(
            concat!(
                r#"SPARSE_MNA_OBSERVE {{"schema":1,"case":{},"stage":"unscaled","dimension":{},"#,
                r#""row_labels":{},"column_labels":{},"offsets":{:?},"indices":{:?},"coefficient_bits":{},"rhs_bits":{}}}"#,
            ),
            quote(case),
            a.rhs.len(),
            labels(rows),
            labels(cols),
            a.offsets,
            a.indices,
            bits(&a.values),
            bits(&a.rhs)
        );
        COUNT.set(COUNT.get() + 1);
    }

    pub(super) fn active() -> bool {
        CASE.get().is_some()
    }

    pub(super) fn factored(pivots: &[Option<usize>], pivot_bits: &[u64], f: &FactorStats) {
        let Some(case) = CASE.get() else { return };
        let pivot_rows = pivots.iter().map(|p| p.unwrap()).collect::<Vec<_>>();
        assert_eq!(pivot_rows.len(), pivot_bits.len());
        let min = pivot_bits
            .iter()
            .fold(f64::INFINITY, |m, b| m.min(f64::from_bits(*b).abs()));
        assert_eq!(min.to_bits(), f.min_pivot.to_bits());
        let pivot_bits = pivot_bits
            .iter()
            .map(|v| format!(r#""{v:016x}""#))
            .collect::<Vec<_>>()
            .join(",");
        println!(
            concat!(
                r#"SPARSE_MNA_OBSERVE {{"schema":1,"case":{},"stage":"factored","pivot_rows":{:?},"#,
                r#""pivot_bits":[{}],"pivot_ratio_floor_bits":"{:016x}","min_abs_scaled_pivot_bits":"{:016x}","#,
                r#""fill_insertions":{},"peak_live_nnz":{},"elimination_work":{},"pivot_reorders":{}}}"#,
            ),
            quote(case),
            pivot_rows,
            pivot_bits,
            PIVOT_FLOOR.to_bits(),
            f.min_pivot.to_bits(),
            f.inserted,
            f.peak,
            f.work,
            f.reorders
        );
        COUNT.set(COUNT.get() + 1);
    }

    fn ring() -> String {
        const N: usize = 128;
        let mut deck = String::from(
            "ruat-physics 1\nanalysis sparse-dc\ntime .125 s .34375 s\nground GND\nnode S\n",
        );
        for i in 0..N {
            let _ = writeln!(deck, "node x{i:03}\nnode m{i:03}\nnode y{i:03}");
        }
        deck.push_str("voltage Drive S GND 1 V\n");
        for i in 0..N {
            let j = (i + 1) % N;
            let feed = [1, 2, 4, 8][i % 4];
            let _ = writeln!(
                deck,
                concat!(
                    "resistor RG{i:03} x{i:03} GND 1 ohm\n",
                    "resistor RM{i:03} x{i:03} m{i:03} 1 ohm\n",
                    "resistor RL{i:03} x{i:03} y{i:03} 1 ohm\n",
                    "resistor RH{i:03} x{i:03} x{j:03} 8 ohm\n",
                    "resistor RF{i:03} S x{i:03} {feed} ohm\n",
                    "current-sensor M{i:03} m{i:03} GND\n",
                    "current-controlled-voltage H{i:03} y{i:03} GND M{j:03} .5 ohm"
                ),
                i = i,
                j = j,
                feed = feed,
            );
        }
        deck
    }

    #[test]
    fn sparse_mna_ab() {
        println!();
        for (case, deck, nnz) in [
            ("series-active-absorption", TINY.to_owned(), 17),
            ("ring-128-full", ring(), 2051),
        ] {
            CASE.set(Some(case));
            COUNT.set(0);
            let run = Physics::parse(&deck).and_then(|model| model.simulate());
            CASE.set(None);
            let run = run.unwrap();
            assert_eq!(run.waves.time(), &[0., 0.125, 0.25, 0.34375]);
            assert!(run.json().contains(&format!(r#""unscaled_nnz":{nnz}"#)));
            assert_eq!(COUNT.get(), 2);
        }
    }
}
