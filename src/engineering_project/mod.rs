//! Source-preserving, versioned engineering project envelope. Pure parsing
//! and simulation: no paths, file or process access in the Rust engine.
mod binding_view;
mod canvas;
mod evidence;
mod science;
pub use canvas::CanvasCheck;
pub use evidence::{CheckReport, Evidence, Reference, ReferenceStatus};
pub use science::{MAX_SCIENCE_PROJECT_BYTES, SCIENCE_PROJECT_HEADER, ScienceProject};

use crate::{
    Catalog, Model, PROJECT_LIMIT, Project, Result, Waveforms, Workspace,
    diagnostic::SourceDiagnostic,
    graph::Graph,
    limits::WAVE_BYTES,
    report::{self, quote},
};
use std::{collections::BTreeMap, fmt::Write};

pub const HEADER: &str = "ruat-workbench 1";
pub const MAX_BYTES: usize = 96 * 1024 * 1024;
const MAX_MODEL: usize = 128 * 1024;
const MAX_META: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asset {
    Model,
    Catalog,
    Workspace,
    Reference,
    Evidence,
    View,
    Canvas,
}
impl Asset {
    pub fn name(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Catalog => "catalog",
            Self::Workspace => "workspace",
            Self::Reference => "reference",
            Self::Evidence => "evidence",
            Self::View => "view",
            Self::Canvas => "canvas",
        }
    }
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "model" => Ok(Self::Model),
            "catalog" => Ok(Self::Catalog),
            "workspace" => Ok(Self::Workspace),
            "reference" => Ok(Self::Reference),
            "evidence" => Ok(Self::Evidence),
            "view" => Ok(Self::View),
            "canvas" => Ok(Self::Canvas),
            _ => Err(format!("unknown project asset {s}")),
        }
    }
    fn validate(self, data: &str) -> Result<()> {
        if data.is_empty() || data.len() > self.limit() || data.contains('\0') {
            return Err(format!("invalid or oversized {} asset", self.name()));
        }
        Ok(())
    }
    pub fn limit(self) -> usize {
        match self {
            Self::Model => PROJECT_LIMIT,
            Self::Catalog => crate::DATABASE_LIMIT,
            Self::Workspace => Workspace::FILE_LIMIT,
            Self::Reference => WAVE_BYTES,
            Self::Evidence => MAX_META,
            Self::Canvas | Self::View => 1024 * 1024,
        }
    }
}

#[derive(Default)]
pub struct SourceAssets(BTreeMap<Asset, String>);

impl SourceAssets {
    pub fn new(model: String) -> Result<Self> {
        let mut assets = Self::default();
        assets.insert(Asset::Model, model)?;
        Ok(assets)
    }
    pub fn insert(&mut self, kind: Asset, data: String) -> Result<()> {
        kind.validate(&data)?;
        if self.0.contains_key(&kind) {
            return Err(format!("duplicate {} asset", kind.name()));
        }
        self.0.insert(kind, data);
        Ok(())
    }
    pub fn get(&self, asset: Asset) -> Option<&str> {
        self.0.get(&asset).map(String::as_str)
    }
    pub fn iter(&self) -> impl Iterator<Item = (Asset, &str)> {
        self.0.iter().map(|(k, v)| (*k, v.as_str()))
    }
    /// A length-framed UTF-8 format round-trips BOMs, CRLF and unknown
    /// source-language comments without treating source content as framing.
    pub fn decode(raw: &str) -> Result<Self> {
        if raw.len() > MAX_BYTES {
            return Err("project envelope exceeds byte limit".into());
        }
        let Some(mut rest) = raw.strip_prefix(HEADER).and_then(|s| s.strip_prefix('\n')) else {
            return Err("unsupported workbench project format (expected ruat-workbench 1)".into());
        };
        let mut out = Self::default();
        loop {
            if rest == "end\n" {
                return Ok(out);
            }
            let (line, body) = rest.split_once('\n').ok_or("truncated project framing")?;
            let (asset, n) = line.split_once(' ').ok_or("invalid asset header")?;
            if n.is_empty() || n.len() > 9 || !n.bytes().all(|b| b.is_ascii_digit()) {
                return Err("invalid asset byte length".into());
            }
            let count = n.parse::<usize>().map_err(|_| "invalid asset length")?;
            let kind = Asset::parse(asset)?;
            if count == 0 || count > kind.limit() {
                return Err(format!("invalid {} asset byte length", kind.name()));
            }
            let data = body
                .get(..count)
                .ok_or("truncated asset or invalid UTF-8 byte boundary")?;
            rest = body[count..]
                .strip_prefix('\n')
                .ok_or("missing asset delimiter")?;
            out.insert(kind, data.to_owned())?;
        }
    }
    pub fn encode(&self) -> String {
        let mut data = format!("{HEADER}\n");
        for (asset, s) in self.iter() {
            let _ = writeln!(data, "{} {}", asset.name(), s.len());
            data.push_str(s);
            data.push('\n');
        }
        data.push_str("end\n");
        data
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    Graph,
    LegacyEquation,
    LockedEquation,
}
impl ModelKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Graph => "ruat-graph 1",
            Self::LegacyEquation => "ruat 1",
            Self::LockedEquation => "ruat 2",
        }
    }
    pub fn detect(raw: &str) -> Result<Self> {
        let header = raw
            .trim_start_matches('\u{feff}')
            .lines()
            .next()
            .ok_or("missing model header")?;
        if header == "ruat 1" {
            return Ok(Self::LegacyEquation);
        }
        if header == "ruat 2" {
            return Ok(Self::LockedEquation);
        }
        let first = raw
            .trim_start_matches('\u{feff}')
            .lines()
            .map(|l| l.split('#').next().unwrap_or_default().trim())
            .find(|l| !l.is_empty());
        if first == Some("ruat-graph 1") {
            return Ok(Self::Graph);
        }
        Err("unsupported model version; expected ruat-graph 1, ruat 1, or ruat 2".into())
    }
}
enum Engine {
    Graph(Graph),
    Legacy(Model),
    Locked(Box<Project>),
}

fn source_engine(
    source: &str,
    catalog: Option<&str>,
) -> std::result::Result<(ModelKind, Engine), SourceDiagnostic> {
    let kind = ModelKind::detect(source)?;
    let engine = match (kind, catalog) {
        (ModelKind::Graph, None) => Engine::Graph(Graph::parse_source(source)?),
        // The locked document parser's errors can refer to its nested model,
        // database or workspace. Don't treat any such line as an outer line.
        (ModelKind::LockedEquation, None) => Engine::Locked(Box::new(Project::parse(source)?)),
        (ModelKind::LegacyEquation, Some(table)) if source.len() <= MAX_MODEL => {
            let catalog = Catalog::parse(table)?;
            let model = Model::checked(&catalog, source)
                .map_err(|e| SourceDiagnostic::new(e.detail, e.line, None))?;
            Engine::Legacy(model)
        }
        (ModelKind::LegacyEquation, None) => {
            return Err("ruat 1 requires a pinned catalog asset".into());
        }
        (ModelKind::LegacyEquation, _) => return Err("legacy model exceeds byte limit".into()),
        _ => return Err("catalog asset only applies to ruat 1".into()),
    };
    Ok((kind, engine))
}

pub struct EngineeringProject {
    assets: SourceAssets,
    kind: ModelKind,
    engine: Engine,
    workspace: Option<Workspace>,
    reference: Option<Reference>,
    hierarchy: bool,
}
impl EngineeringProject {
    pub fn compile(assets: SourceAssets) -> Result<Self> {
        let hierarchy = canvas::validate_hierarchy(&assets)?;
        let source = assets.get(Asset::Model).ok_or("missing model asset")?;
        let (kind, engine) =
            source_engine(source, assets.get(Asset::Catalog)).map_err(|issue| issue.detail)?;
        let external = assets
            .get(Asset::Workspace)
            .map(Workspace::parse)
            .transpose()?;
        let embedded = if let Engine::Locked(p) = &engine {
            p.workspace()
        } else {
            None
        };
        if embedded.is_some() && external.is_some() {
            return Err("workspace already embedded in locked equation".into());
        }
        let workspace = external.or_else(|| embedded.cloned());
        let reference = match (assets.get(Asset::Reference), assets.get(Asset::Evidence)) {
            (Some(csv), Some(meta)) => Some(Reference::parse(csv, meta)?),
            (None, None) => None,
            _ => return Err("reference and evidence assets must be provided together".into()),
        };
        Ok(Self {
            assets,
            kind,
            engine,
            workspace,
            reference,
            hierarchy,
        })
    }
    pub fn open(bytes: &str) -> Result<Self> {
        Self::compile(SourceAssets::decode(bytes)?)
    }
    pub fn kind(&self) -> ModelKind {
        self.kind
    }
    pub fn assets(&self) -> &SourceAssets {
        &self.assets
    }
    pub fn source(&self) -> &str {
        self.assets
            .get(Asset::Model)
            .expect("validated model asset")
    }
    pub fn workspace(&self) -> Option<&Workspace> {
        self.workspace.as_ref()
    }
    pub fn encode(&self) -> String {
        self.assets.encode()
    }
    pub fn graph(&self) -> Option<&Graph> {
        match &self.engine {
            Engine::Graph(g) => Some(g),
            _ => None,
        }
    }
    pub fn evidence(&self) -> Option<&Evidence> {
        self.reference.as_ref().map(Reference::evidence)
    }
    /// Checks draft model source against the current locked input assets. This
    /// does not run the model, check comparison evidence, update the canvas,
    /// modify the loaded snapshot or grant Save As permission.
    pub fn check_draft(&self, source: &str) -> std::result::Result<(), SourceDiagnostic> {
        if self.hierarchy {
            return Err("P_CANVAS_HIERARCHY_CLIENT use the typed hierarchy instead of editing its projected Model".into());
        }
        Asset::Model.validate(source)?;
        let (_, engine) = source_engine(source, self.assets.get(Asset::Catalog))?;
        if let Engine::Locked(project) = engine
            && project.workspace().is_some()
            && self.assets.get(Asset::Workspace).is_some()
        {
            return Err("workspace already embedded in locked equation".into());
        }
        Ok(())
    }
    /// Source edits never silently retain an old reference as if applicable
    /// to the new model. Either refuse or explicitly detach the stale pair.
    pub fn with_source(&self, source: String, detach_reference: bool) -> Result<Self> {
        if self.hierarchy {
            return Err("P_CANVAS_HIERARCHY_CLIENT the projected Model is read-only".into());
        }
        if source == self.source() {
            return Self::open(&self.encode());
        }
        if self.reference.is_some() && !detach_reference {
            return Err(
                "model edited: fixed reference must be explicitly detached or rebuilt".into(),
            );
        }
        let mut assets = SourceAssets::new(source)?;
        for (a, s) in self.assets.iter() {
            if matches!(a, Asset::Model | Asset::Reference | Asset::Evidence) {
                continue;
            }
            // A compiled graph's canvas may no longer match the edited source.
            if a == Asset::Canvas {
                return Err("source is read-only when the project has an attached canvas".into());
            }
            assets.insert(a, s.into())?;
        }
        Self::compile(assets)
    }
    /// Produce a replacement for one cell in an attached workspace. The graph,
    /// comparison rules, canvas, and original archive are not changed.
    pub fn with_workspace_cell(
        &self,
        name: &str,
        row: usize,
        col: usize,
        real: f64,
        imag: Option<f64>,
    ) -> Result<Self> {
        if self.kind != ModelKind::Graph || self.assets.get(Asset::Workspace).is_none() {
            return Err("matrix editing requires an attached workspace on a signal graph".into());
        }
        if self.reference.is_some() {
            return Err("projects with a pinned reference are read-only for matrix edits".into());
        }
        if !real.is_finite() || imag.is_some_and(|v| !v.is_finite()) {
            return Err("matrix entries must be finite".into());
        }
        let mut ws = self.workspace.clone().ok_or("missing workspace")?;
        let value = ws.numeric(name)?;
        let (r, c) = value.dims();
        let (Some(i), Some(j)) = (row.checked_sub(1), col.checked_sub(1)) else {
            return Err("workspace cell indices are one-based".into());
        };
        if i >= r || j >= c {
            return Err(format!("workspace cell must fit {r} rows by {c} columns"));
        }
        let mut re = value.real().clone();
        re[(i, j)] = real;
        let new =
            match (value.imaginary(), imag) {
                (Some(part), Some(v)) => {
                    let mut im = part.clone();
                    im[(i, j)] = v;
                    crate::Numeric::complex(re, im)?
                }
                (None, None) => re.into(),
                _ => return Err(
                    "enter both parts for complex values and only the real part for real values"
                        .into(),
                ),
            };
        ws.insert_numeric(name, new)?;
        let mut assets = SourceAssets::default();
        for (role, data) in self.assets.iter() {
            assets.insert(
                role,
                if role == Asset::Workspace {
                    ws.encode()
                } else {
                    data.to_owned()
                },
            )?;
        }
        Self::compile(assets)
    }

    pub fn inspection(&self) -> String {
        let items = self
            .assets
            .iter()
            .map(|(k, v)| format!(r#"{{"role":{},"bytes":{}}}"#, quote(k.name()), v.len()))
            .collect::<Vec<_>>()
            .join(",");
        let variables = self.workspace().map_or(0, |w| w.variables().len());
        let shapes=self.workspace().map_or_else(String::new,|ws|
            ws.variables().iter().map(|(name,value)|{
                let (rows,cols)=value.dims();
                let preview=|section:&crate::Matrix|section.values().iter().take(6)
                    .map(|v|v.to_string()).collect::<Vec<_>>().join(",");
                let real=preview(value.real());
                let imag=value.imaginary().map_or_else(||"null".into(),|m|format!("[{}]",preview(m)));
                format!(r#"{{"name":{},"rows":{rows},"cols":{cols},"real":[{real}],"imag":{imag}}}"#,quote(name))
            }).collect::<Vec<_>>().join(",")
        );
        let blocks = self.graph().map_or(0, |g| g.blocks().count());
        let evidence = self
            .evidence()
            .map_or_else(|| "null".into(), Evidence::json);
        format!(
            r#"{{"schema":1,"status":"validated","model":{},"blocks":{blocks},"workspace_variables":{variables},"variables":[{shapes}],"assets":[{items}],"reference":{evidence}}}"#,
            quote(self.kind.name())
        )
    }
    pub fn run(&self) -> Result<Computation> {
        // Recompute the canonical projection before running, not a hash or a
        // comparison of sampled results. All archive-run routes share this.
        if self.hierarchy && !canvas::validate_hierarchy(&self.assets)? {
            return Err("P_CANVAS_HIERARCHY missing verified typed hierarchy".into());
        }
        let (waves, engine_result, point_checks) = match &self.engine {
            Engine::Graph(g) => {
                let r = g.run()?;
                let json = r.json();
                (r.waves, json, "unchecked")
            }
            Engine::Legacy(m) => legacy(m.run()?)?,
            Engine::Locked(p) => legacy(p.run()?)?,
        };
        let independent = self
            .reference
            .as_ref()
            .map_or_else(CheckReport::unchecked, |r| r.compare(&waves));
        Ok(Computation {
            waves,
            engine_result,
            point_checks,
            independent,
        })
    }
}
fn legacy(r: crate::Run) -> Result<(Waveforms, String, &'static str)> {
    Ok((Waveforms::from_run(&r)?, report::json(&r), r.status()))
}

pub struct Computation {
    pub waves: Waveforms,
    pub engine_result: String,
    pub point_checks: &'static str,
    pub independent: CheckReport,
}
impl Computation {
    /// Command exit codes preserve the legacy distinction between unchecked
    /// computation (3), numerical mismatch (1), and invalid evidence (2).
    pub fn exit(&self) -> u8 {
        match (self.point_checks, self.independent.status) {
            (_, ReferenceStatus::Error) => 2,
            ("fail", _) | (_, ReferenceStatus::Fail) => 1,
            ("pass", _) | (_, ReferenceStatus::Pass) => 0,
            _ => 3,
        }
    }
    pub fn json(&self) -> String {
        let status = match self.exit() {
            0 => "pass",
            1 => "fail",
            2 => "error",
            _ => "unchecked",
        };
        format!(
            r#"{{"schema":1,"kind":"ruat-workbench-run","status":"{status}","point_checks":{},"reference":{},"engine":{},"preview":{}}}"#,
            quote(self.point_checks),
            self.independent.json(),
            self.engine_result,
            self.preview()
        )
    }
    /// This preview only chooses existing points; exact exports and checks
    /// continue to use the complete, potentially nonuniform time axis.
    fn preview(&self) -> String {
        let time = self.waves.time();
        let n = time.len().min(241);
        let indices: Vec<_> = if n <= 1 {
            vec![0]
        } else {
            (0..n).map(|i| i * (time.len() - 1) / (n - 1)).collect()
        };
        let list = |x: &[f64]| {
            indices
                .iter()
                .map(|&i| x[i].to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        let t = list(time);
        let ch = self
            .waves
            .channels()
            .iter()
            .map(|x| {
                format!(
                    r#"{{"name":{},"unit":{},"values":[{}]}}"#,
                    quote(&x.name),
                    quote(&x.unit),
                    list(&x.values)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"samples":{},"time_s":[{t}],"channels":[{ch}]}}"#,
            time.len()
        )
    }
}
