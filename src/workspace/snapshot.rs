//! Data-only snapshots. History is never evaluated while loading.
use super::{LIMIT, Matrix, Result, Workspace, number};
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

    pub fn encode(&self) -> String {
        let mut out = String::from("ruat-workspace 1\n");
        for (name, m) in self.variables() {
            let (r, c) = m.dims();
            let _ = write!(out, "var\t{name}\t{r}\t{c}\t");
            for (i, x) in m.values().iter().enumerate() {
                if i != 0 {
                    out.push(',')
                }
                let _ = write!(out, "{x:?}");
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
        if lines.next() != Some("ruat-workspace 1") {
            return Err("expected ruat-workspace 1".into());
        }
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
                ws.read_variable(line)
                    .map_err(|err| format!("workspace row {}: {err}", i + 2))?;
            }
        }
        Ok(ws)
    }
    fn read_variable(&mut self, line: &str) -> Result<()> {
        let fields: Vec<_> = line.splitn(5, '\t').collect();
        let ["var", name, rows, cols, raw] = fields.as_slice() else {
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
        let values = raw
            .split(',')
            .take(n + 1)
            .map(number)
            .collect::<Result<Vec<_>>>()?;
        self.insert(name, Matrix::new(rows, cols, values)?)
    }
}
