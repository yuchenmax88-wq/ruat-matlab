//! Data-only snapshots. History is never evaluated while loading.
use super::{LIMIT, Matrix, Numeric, Result, Workspace, number};
use std::fmt::Write;

fn unescape(raw: &str) -> Result<String> {
    let mut text = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        text.push(if ch == '\\' {
            match chars.next() {
                Some('\\') => '\\',
                Some('n') => '\n',
                Some('r') => '\r',
                _ => return Err("invalid history escape".into()),
            }
        } else {
            ch
        });
    }
    Ok(text)
}

impl Workspace {
    pub const FILE_LIMIT: usize = 6 * 1024 * 1024;

    pub(super) fn has_complex(&self) -> bool {
        self.variables().values().any(|m| m.imaginary().is_some())
    }
    pub fn encode(&self) -> String {
        let mut out = String::from(if self.has_complex() {
            "ruat-workspace 2\n"
        } else {
            "ruat-workspace 1\n"
        });
        for (name, m) in self.variables() {
            let (r, c) = m.dims();
            let kind = if m.imaginary().is_some() {
                "complex"
            } else {
                "var"
            };
            let _ = write!(out, "{kind}\t{name}\t{r}\t{c}");
            for part in std::iter::once(m.real()).chain(m.imaginary()) {
                out.push('\t');
                for (i, x) in part.values().iter().enumerate() {
                    if i != 0 {
                        out.push(',')
                    }
                    let _ = write!(out, "{x:?}");
                }
            }
            out.push('\n');
        }
        for script in self.history() {
            out.push_str("history\t");
            out.push_str(
                &script
                    .replace('\\', "\\\\")
                    .replace('\r', "\\r")
                    .replace('\n', "\\n"),
            );
            out.push('\n');
        }
        out
    }

    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > Self::FILE_LIMIT {
            return Err("workspace file too large".into());
        }
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let complex = match lines.next() {
            Some("ruat-workspace 1") => false,
            Some("ruat-workspace 2") => true,
            _ => return Err("unsupported workspace version".into()),
        };
        let mut ws = Self::default();
        let mut bytes = 0;
        for (i, line) in lines.enumerate() {
            if let Some(raw) = line.strip_prefix("history\t") {
                let script = unescape(raw)?;
                bytes += script.len();
                if script.len() > 128 * 1024 || bytes > 256 * 1024 || ws.history.len() >= 100 {
                    return Err("workspace history limit".into());
                }
                ws.history.push(script);
            } else {
                ws.read_variable(line, complex)
                    .map_err(|err| format!("workspace row {}: {err}", i + 2))?;
            }
        }
        Ok(ws)
    }
    fn read_variable(&mut self, line: &str, complex: bool) -> Result<()> {
        let fields: Vec<_> = line.splitn(6, '\t').collect();
        let [kind, name, rows, cols, raw, tail @ ..] = fields.as_slice() else {
            return Err("expected variable or history".into());
        };
        if self.vars.contains_key(*name) {
            return Err(format!("duplicate variable {name}"));
        }
        let rows = rows.parse::<usize>().map_err(|_| "invalid rows")?;
        let cols = cols.parse::<usize>().map_err(|_| "invalid columns")?;
        let n = rows
            .checked_mul(cols)
            .filter(|n| (1..=LIMIT).contains(n))
            .ok_or("invalid shape")?;
        let parse = |s: &str| {
            Matrix::new(
                rows,
                cols,
                s.split(',')
                    .take(n + 1)
                    .map(number)
                    .collect::<Result<Vec<_>>>()?,
            )
        };
        match (*kind, tail) {
            ("var", []) => self.insert(name, parse(raw)?),
            ("complex", [im]) if complex => {
                self.insert_numeric(name, Numeric::complex(parse(raw)?, parse(im)?)?)
            }
            _ => Err("invalid variable type or columns".into()),
        }
    }
}
