//! Self-contained simulation snapshots.
use crate::{Catalog, Database, Matrix, Model, Result, Run, Workspace, identifier};
use std::collections::{BTreeMap, BTreeSet};

pub const PROJECT_LIMIT: usize = 8 * 1024 * 1024;

/// A snapshot owns only the selected rows. Reopening never looks up a newer revision.
pub struct Project {
    model: String,
    compiled: Model,
    bindings: BTreeMap<String, String>,
    data: String,
    workspace: Option<Workspace>,
}
impl Project {
    pub fn pack<'a>(
        db: &Database,
        model: &str,
        bindings: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self> {
        if model.len() > 128 * 1024 {
            return Err("model too large".into());
        }
        let mut selected = BTreeMap::new();
        let mut parts = BTreeMap::new();
        let mut rows = BTreeMap::new();
        for binding in bindings {
            let (slot, key) = binding.split_once('=').ok_or("expected SLOT=ID@REV")?;
            if !identifier(slot) || selected.len() >= 128 {
                return Err("invalid slot or too many bindings".into());
            }
            if selected.insert(slot.to_owned(), key.to_owned()).is_some() {
                return Err(format!("duplicate slot {slot}"));
            }
            let rec =
                db.0.get(key)
                    .ok_or_else(|| format!("missing record {key}"))?;
            rec.bind(slot, &mut parts)?;
            rows.insert(key, rec);
        }
        if selected.is_empty() {
            return Err("missing bindings".into());
        }
        let used: BTreeSet<_> = model
            .lines()
            .filter_map(|s| {
                let mut words = s.split('#').next()?.split_whitespace();
                if words.next()? == "use" {
                    words.nth(1)?.split('.').next()
                } else {
                    None
                }
            })
            .collect();
        if let Some(slot) = selected.keys().find(|k| !used.contains(k.as_str())) {
            return Err(format!("unused slot {slot}"));
        }
        Ok(Self {
            compiled: Model::parse(&Catalog(parts), model)?,
            model: model.into(),
            workspace: None,
            bindings: selected,
            data: Database::encode_rows(rows.values().copied()),
        })
    }
    pub fn with_workspace(mut self, ws: Workspace) -> Self {
        self.workspace = Some(ws);
        self
    }
    pub fn workspace(&self) -> Option<&Workspace> {
        self.workspace.as_ref()
    }
    pub fn into_workspace(self) -> Option<Workspace> {
        self.workspace
    }
    pub fn encode(&self) -> String {
        let mut out = String::from("ruat 2\n");
        for (slot, key) in &self.bindings {
            out.push_str(&format!("{slot}={key}\n"))
        }
        out.push_str("[database]\n");
        out.push_str(&self.data);
        if let Some(ws) = &self.workspace {
            out.push_str("[workspace]\n");
            out.push_str(&ws.encode())
        }
        out.push_str("[model]\n");
        out.push_str(&self.model);
        out
    }
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > PROJECT_LIMIT {
            return Err("project too large".into());
        }
        let normalized = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let body = normalized
            .strip_prefix("ruat 2\n")
            .ok_or("expected ruat 2")?;
        let (bindings, rest) = body
            .split_once("\n[database]\n")
            .ok_or("missing database")?;
        let (data, model) = rest.split_once("\n[model]\n").ok_or("missing model")?;
        let (data, ws) = match data.split_once("\n[workspace]\n") {
            Some((db, text)) => (db, Some(Workspace::parse(text)?)),
            None => (data, None),
        };
        let db = Database::parse(data)?;
        let mut project = Self::pack(&db, model, bindings.lines())?;
        project.workspace = ws;
        if project.bindings.values().collect::<BTreeSet<_>>().len() != db.0.len() {
            return Err("unused database row".into());
        }
        Ok(project)
    }
    pub(crate) fn bindings_for_inspection(&self) -> &[crate::model::Binding] {
        &self.compiled.bindings
    }
    pub fn run(&self) -> Result<Run> {
        self.compiled.run()
    }
    /// Workspace vectors and CSV input share the same finite, row-major Matrix.
    pub fn sweep(
        &self,
        slot: &str,
        unit: &str,
        values: &Matrix,
    ) -> Result<Vec<Vec<(String, String, f64)>>> {
        Ok(self
            .grid(&[Axis { slot, unit, values }])?
            .into_iter()
            .map(|case| case.outputs)
            .collect())
    }

    /// Cartesian product in the order supplied. The last axis changes fastest.
    /// Validate every input before integrating the first case.
    pub fn grid(&self, axes: &[Axis<'_>]) -> Result<Vec<GridCase>> {
        if !(1..=8).contains(&axes.len()) {
            return Err("expected 1..8 axes".into());
        }
        let model = &self.compiled;
        let mut seen = BTreeSet::new();
        let mut indices = Vec::new();
        let mut canonical = Vec::new();
        let mut count = 1usize;
        for axis in axes {
            if !seen.insert(axis.slot) {
                return Err(format!("duplicate axis {}", axis.slot));
            }
            let (r, c) = axis.values.dims();
            if r.min(c) != 1 || r.max(c) > 64 {
                return Err("expected a vector of 1..64 values".into());
            }
            count *= r.max(c);
            if count > crate::limits::GRID_CASES {
                return Err("grid exceeds 4096 combinations".into());
            }
            let mut slots = Vec::new();
            let u = crate::Unit::parse(axis.unit)?;
            for item in model.bindings.iter().filter(|p| p.id == axis.slot) {
                let target = crate::Unit::parse(&item.unit)?;
                if u.dimension != target.dimension
                    || u.legacy_parameter_kind() != target.legacy_parameter_kind()
                {
                    return Err(format!("unit mismatch for {}", axis.slot));
                }
                for &v in axis.values.values() {
                    // A compatible composite source unit may not carry the
                    // original parameter's constraint. Check the target too.
                    crate::units::validate_value(&item.unit, u.convert(v, target)?)
                        .map_err(|e| format!("{}: {e}", axis.slot))?;
                }
                slots.push(item.index);
            }
            if slots.is_empty() {
                return Err(format!("unknown slot {}", axis.slot));
            }
            for &value in axis.values.values() {
                crate::units::validate_value(axis.unit, value)
                    .map_err(|e| format!("{}: {e}", axis.slot))?;
            }
            canonical.push(
                axis.values
                    .values()
                    .iter()
                    .map(|&x| u.to_si(x))
                    .collect::<Result<Vec<_>>>()?,
            );
            indices.push(slots);
        }
        let work = (model.program.initial.len() + 1) * model.steps;
        if work > crate::limits::GRID_WORK / count {
            return Err("sweep work limit".into());
        }
        let mut cases = Vec::with_capacity(count);
        let mut state = model.program.initial.clone();
        for i in 0..count {
            state.copy_from_slice(&model.program.initial);
            let mut inputs = vec![0.; axes.len()];
            let mut remaining = i;
            for j in (0..axes.len()).rev() {
                let values = axes[j].values.values();
                let k = remaining % values.len();
                inputs[j] = values[k];
                remaining /= values.len();
                for &slot in &indices[j] {
                    state[slot] = canonical[j][k]
                }
            }
            model
                .integrate(&mut state, |_| Ok(()))
                .map_err(|e| format!("case {}: {e}", i + 1))?;
            let outputs = model
                .traces
                .iter()
                .map(|o| {
                    Ok((
                        o.name.clone(),
                        o.unit.clone(),
                        o.display.from_si(state[o.index])?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            cases.push(GridCase { inputs, outputs });
        }
        Ok(cases)
    }
}

pub struct Axis<'a> {
    pub slot: &'a str,
    pub unit: &'a str,
    pub values: &'a Matrix,
}

#[derive(Debug)]
pub struct GridCase {
    pub inputs: Vec<f64>,
    pub outputs: Vec<(String, String, f64)>,
}
