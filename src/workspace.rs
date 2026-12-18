//! Small numeric script subset. No shell, network, filesystem, dynamic code or user functions.
use crate::array::{positive, real_function, scalar};
use crate::{Catalog, Matrix, Numeric, Result, identifier, matrix::LIMIT, number, report::quote};
use std::collections::BTreeMap;
mod snapshot;

#[derive(Default, Clone, Debug)]
pub struct Workspace {
    vars: BTreeMap<String, Numeric>,
    history: Vec<String>,
}
impl Workspace {
    pub fn variables(&self) -> &BTreeMap<String, Numeric> {
        &self.vars
    }
    pub fn history(&self) -> &[String] {
        &self.history
    }
    pub fn get(&self, name: &str) -> Result<&Matrix> {
        self.numeric(name)?.as_real()
    }
    pub fn numeric(&self, name: &str) -> Result<&Numeric> {
        self.vars
            .get(name)
            .ok_or_else(|| format!("unknown variable {name}"))
    }
    pub fn insert(&mut self, key: &str, val: Matrix) -> Result<()> {
        self.insert_numeric(key, val.into())
    }
    pub fn insert_numeric(&mut self, key: &str, val: Numeric) -> Result<()> {
        if !identifier(key) {
            return Err(format!("invalid name {key}"));
        }
        if val.real().values().iter().any(|v| !v.is_finite()) {
            return Err("non-finite workspace value".into());
        }
        let used: usize = self
            .vars
            .iter()
            .filter(|(k, _)| *k != key)
            .map(|(_, m)| m.storage())
            .sum();
        if used + val.storage() > crate::limits::WORKSPACE_SCALARS
            || (!self.vars.contains_key(key) && self.vars.len() >= 128)
        {
            return Err("workspace limit".into());
        }
        self.vars.insert(key.into(), val);
        Ok(())
    }
    /// Transactional: errors never leave partially updated variables behind.
    pub fn eval(&mut self, src: &str) -> Result<Vec<String>> {
        if src.len() > 128 * 1024 {
            return Err("script exceeds 128 KiB".into());
        }
        let mut next = self.clone();
        let mut output = Vec::new();
        let mut count = 0;
        let mut budget = crate::limits::SCRIPT_WORK;
        for (i, raw) in src.trim_start_matches('\u{feff}').lines().enumerate() {
            let code = raw.split('%').next().unwrap_or("");
            let leading = code.len() - code.trim_start().len();
            let line = code.trim();
            let mut brackets = 0i32;
            let mut start = 0;
            for (pos, ch) in line.char_indices().chain([(line.len(), '\n')]) {
                match ch {
                    '[' => brackets += 1,
                    ']' => brackets -= 1,
                    ';' if brackets != 0 => continue,
                    ';' | '\n' => {
                        let segment = &line[start..pos];
                        let stmt = segment.trim();
                        let column =
                            1 + leading + start + (segment.len() - segment.trim_start().len());
                        start = pos + 1;
                        if stmt.is_empty() {
                            continue;
                        }
                        count += 1;
                        if count > 512 {
                            return Err("script exceeds 512 statements".into());
                        }
                        let name = next
                            .statement(stmt, column, &mut budget)
                            .map_err(|e| format!("line {}: {e}", i + 1))?;
                        if ch != ';' {
                            let v = next.numeric(&name)?;
                            let msg = if v.storage() > 64 {
                                format!("{:?}", v.dims())
                            } else if let Some(im) = v.imaginary() {
                                format!("real:\n{}imag:\n{}", v.real().csv(), im.csv())
                            } else {
                                v.real().csv()
                            };
                            output.push(format!("{name} =\n{}", msg.trim_end()));
                        }
                    }
                    _ => (),
                }
            }
        }
        if count == 0 {
            return Err("empty script".into());
        }
        next.history.push(src.trim().into());
        while next.history.len() > 100
            || next.history.iter().map(String::len).sum::<usize>() > 256 * 1024
        {
            next.history.remove(0);
        }
        *self = next;
        Ok(output)
    }
    fn statement(&mut self, stmt: &str, column: usize, budget: &mut u64) -> Result<String> {
        if !stmt.is_ascii() || stmt.len() > 8192 {
            return Err("expression must be ASCII up to 8192 bytes".into());
        }
        let (name, expr) = stmt
            .split_once('=')
            .map_or(("ans", stmt), |(k, v)| (k.trim(), v));
        let mut parser = Parser {
            s: expr,
            ws: self,
            budget,
            expression_len: expr.len(),
            expression_column: column + stmt.len() - expr.len(),
        };
        let result = parser.expr(0, 0, EndScope::Direct)?;
        if !parser.s.trim().is_empty() {
            return Err(format!("unexpected token near {}", parser.s));
        }
        self.insert_numeric(name, result)?;
        Ok(name.into())
    }
    pub fn bind(&self, db: &mut Catalog, id: &str, name: &str) -> Result<()> {
        let x = self.get(name)?.scalar()?;
        let item =
            db.0.get_mut(id)
                .ok_or_else(|| format!("unknown catalog ID {id}"))?;
        crate::units::validate_value(&item.symbol, x).map_err(|e| format!("{id} {e}"))?;
        item.value = x;
        item.source = format!("workspace/{name}");
        Ok(())
    }
    pub fn json(&self) -> String {
        let list = self
            .vars
            .iter()
            .map(|(key, m)| {
                let array = |m: &Matrix| {
                    m.values()
                        .iter()
                        .map(|x| x.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                };
                let data = array(m.real());
                let extra = m
                    .imaginary()
                    .map(|im| format!(r#","dtype":"complex128","imag":[{}]"#, array(im)))
                    .unwrap_or_default();
                let (rows, cols) = m.dims();
                format!(
                    r#"{}:{{"rows":{rows},"cols":{cols},"data":[{data}],"kind":"{}"{extra}}}"#,
                    quote(key),
                    m.real().kind()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let schema = if self.has_complex() { 2 } else { 1 };
        format!(
            r#"{{"schema":{schema},"status":"computed","layout":"row-major","variables":{{{list}}}}}"#
        )
    }
}

fn literal(raw: &str) -> Result<Matrix> {
    let mut cols = None;
    let mut v = Vec::new();
    let mut rows = 0;
    for row in raw.split(';') {
        let start = v.len();
        for group in row.split(',') {
            if group.trim().is_empty() {
                return Err("expected numeric matrix entry".into());
            }
            for word in group.split_whitespace() {
                v.push(number(word)?)
            }
        }
        let len = v.len() - start;
        if *cols.get_or_insert(len) != len {
            return Err("ragged matrix literal".into());
        }
        rows += 1;
    }
    Matrix::new(rows, cols.unwrap_or(0), v)
}
fn function(name: &str, mut args: Vec<Numeric>) -> Result<Numeric> {
    if name == "complex" && args.len() == 2 {
        let mut a = args[0].as_real()?.clone();
        let mut b = args[1].as_real()?.clone();
        if a.dims() == (1, 1) {
            let (r, c) = b.dims();
            a = Matrix::fill(r, c, a.scalar()?)?
        }
        if b.dims() == (1, 1) {
            let (r, c) = a.dims();
            b = Matrix::fill(r, c, b.scalar()?)?
        }
        return Numeric::complex(a, b);
    }
    if args.len() == 1
        && (args[0].imaginary().is_some() || matches!(name, "real" | "imag" | "angle" | "conj"))
    {
        return args.remove(0).unary(name);
    }
    let args = args
        .into_iter()
        .map(|x| x.into_real())
        .collect::<Result<Vec<_>>>()?;
    Ok(real_function(name, args)?.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EndScope {
    Direct,
    FunctionArgument,
    ArraySelector,
}

#[derive(Clone, Copy)]
struct EndSpan {
    column: usize,
}

impl EndSpan {
    fn error(self, code: &str, detail: &str) -> String {
        let start = self.column;
        let end = start + "end".len();
        format!("{code} columns {start}..{end}: {detail}")
    }

    fn context_error(self, scope: EndScope) -> String {
        if scope == EndScope::ArraySelector {
            self.error(
                "P_END_SELECTOR",
                "unbound end must be a bare, non-nested array selector",
            )
        } else {
            self.error(
                "P_END_CONTEXT",
                "unbound end is only supported as a whole array selector",
            )
        }
    }

    fn arity_error(self) -> String {
        self.error(
            "P_END_ARITY",
            "bare end requires one or two array selectors",
        )
    }
}

#[derive(Clone, Copy)]
enum PendingSelector {
    All,
    Index(usize),
    End(EndSpan),
}

// Recognize the language's whole ASCII identifier, never a prefix of
// another identifier. The returned token is a suffix of the original input
// and remains distinct from any on-the-fly trimmed parser position.
fn end_token(source: &str) -> Option<(&str, &str)> {
    let at = source.trim_start();
    let after = at.strip_prefix("end")?;
    (!after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')).then_some((at, after))
}

struct Parser<'a> {
    s: &'a str,
    ws: &'a Workspace,
    budget: &'a mut u64,
    expression_len: usize,
    expression_column: usize,
}
impl Parser<'_> {
    fn end_span(&self, at: &str) -> EndSpan {
        EndSpan {
            column: self.expression_column + self.expression_len - at.len(),
        }
    }
    fn charge(&mut self, work: u64) -> Result<()> {
        *self.budget = self.budget.checked_sub(work).ok_or("script work limit")?;
        Ok(())
    }
    fn charge_binary(&mut self, l: &Numeric, op: &str, r: &Numeric) -> Result<()> {
        let (m, n) = (l.dims().0 as u64, l.dims().1 as u64);
        let p = r.dims().1 as u64;
        let complex = l.imaginary().is_some() || r.imaginary().is_some();
        let factor = if complex { 4 } else { 1 };
        let cost = match op {
            "*" if m * n > 1 && r.dims() != (1, 1) => factor * m * n * p,
            "\\" if m * n > 1 => (if complex { 8 } else { 1 }) * m * n * (n + p),
            "^" if m == n && n > 1 => {
                let x = r.scalar()?;
                let k = x.abs().min(1024.) as u32;
                let products = k.count_ones() + k.checked_ilog2().unwrap_or(0);
                factor * m * n * n * (u64::from(products) + if x < 0. { 4 } else { 0 })
            }
            _ => l.storage().max(r.storage()) as u64,
        };
        self.charge(cost)
    }
    fn eat(&mut self, token: &str) -> bool {
        self.s = self.s.trim_start();
        if let Some(rest) = self.s.strip_prefix(token) {
            self.s = rest;
            true
        } else {
            false
        }
    }
    fn expr(&mut self, min: u8, d: usize, end_scope: EndScope) -> Result<Numeric> {
        if d > 32 {
            return Err("nesting limit".into());
        }
        let mut v = if self.eat("(") {
            let value = self.expr(0, d + 1, end_scope)?;
            if !self.eat(")") {
                return Err("missing ')'".into());
            }
            value
        } else if self.eat("[") {
            let (body, rest) = self.s.split_once(']').ok_or("missing ']'")?;
            self.s = rest;
            literal(body)?.into()
        } else if self.eat("-") {
            self.expr(3, d + 1, end_scope)?
                .binary("*", scalar(-1.)?.into())?
        } else if self.eat("+") {
            self.expr(3, d + 1, end_scope)?
        } else if self.s.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
            let len = self
                .s
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            let at = self.s;
            let key = &at[..len];
            self.s = &at[len..];
            if self.eat("(") {
                let mut args = Vec::new();
                let mut idx = Vec::new();
                let variable = self.ws.vars.get(key);
                let shadowed = self.ws.vars.contains_key("end");
                let nested_scope = if variable.is_some() || end_scope == EndScope::ArraySelector {
                    EndScope::ArraySelector
                } else {
                    EndScope::FunctionArgument
                };
                loop {
                    if variable.is_some() && self.eat(":") {
                        idx.push(PendingSelector::All);
                    } else if variable.is_some()
                        && end_scope == EndScope::Direct
                        && !shadowed
                        && let Some((token, after)) = end_token(self.s)
                        && after.trim_start().starts_with([',', ')'])
                    {
                        if d == 32 {
                            return Err("nesting limit".into());
                        }
                        idx.push(PendingSelector::End(self.end_span(token)));
                        self.s = after;
                        self.charge(1)?;
                    } else {
                        let arg = self.expr(0, d + 1, nested_scope)?;
                        if variable.is_some() {
                            idx.push(PendingSelector::Index(positive(arg.scalar()?)?));
                        } else {
                            args.push(arg);
                        }
                    }
                    if self.eat(")") {
                        break;
                    }
                    // Only expose the actual unbound end token in the narrow
                    // unsupported range spelling. Do not reclassify other
                    // range syntax, ordinary names or end(...) calls.
                    if variable.is_some()
                        && !shadowed
                        && let Some((token, after)) = self.s.strip_prefix(':').and_then(end_token)
                        && !after.trim_start().starts_with('(')
                    {
                        return Err(self.end_span(token).context_error(EndScope::ArraySelector));
                    }
                    if !self.eat(",") || idx.len() > 2 || args.len() >= 3 {
                        return Err("invalid argument list".into());
                    }
                }
                if let Some(m) = variable {
                    let axes = match idx.len() {
                        1 => [m.real().values().len(), 0],
                        2 => [m.dims().0, m.dims().1],
                        _ => {
                            if let Some(span) = idx.iter().find_map(|i| match *i {
                                PendingSelector::End(span) => Some(span),
                                _ => None,
                            }) {
                                return Err(span.arity_error());
                            }
                            [0, 0]
                        }
                    };
                    let resolved = idx
                        .iter()
                        .enumerate()
                        .map(|(position, selector)| match *selector {
                            PendingSelector::All => None,
                            PendingSelector::Index(n) => Some(n),
                            PendingSelector::End(_) => Some(axes[position]),
                        })
                        .collect::<Vec<_>>();
                    m.selection(&resolved)?
                } else {
                    match (key, args.as_slice()) {
                        ("inv", [m]) => {
                            let n = m.dims().0 as u64;
                            self.charge(2 * n * n * n)?
                        }
                        ("cg", [t, n, _]) => {
                            let n = positive(n.scalar()?)? as u64;
                            self.charge(
                                (n * (t.dims().0 as u64 + 6 * n))
                                    .min(crate::limits::LINEAR_WORK as u64),
                            )?
                        }
                        ("spmv", [t, _, b]) => {
                            self.charge(t.dims().0 as u64 * b.dims().1 as u64)?
                        }
                        _ => (),
                    }
                    function(key, args)?
                }
            } else if key == "end" && !self.ws.vars.contains_key(key) {
                return Err(self.end_span(at).context_error(end_scope));
            } else if key == "pi" && !self.ws.vars.contains_key(key) {
                scalar(std::f64::consts::PI)?.into()
            } else if matches!(key, "i" | "j") && !self.ws.vars.contains_key(key) {
                Numeric::complex(scalar(0.)?, scalar(1.)?)?
            } else {
                self.ws.numeric(key)?.clone()
            }
        } else {
            let (raw, rest) = crate::number_prefix(self.s);
            if raw.is_empty() {
                return Err("expected expression".into());
            }
            self.s = rest;
            let x = scalar(number(raw)?)?;
            if self.s.starts_with(['i', 'j']) {
                self.s = &self.s[1..];
                Numeric::complex(scalar(0.)?, x)?
            } else {
                x.into()
            }
        };
        self.charge(v.storage() as u64)?;
        loop {
            if self.eat("'") {
                self.charge(v.storage() as u64)?;
                v = v.transpose().conjugate()?;
                continue;
            }
            if self.eat(".'") {
                self.charge(v.storage() as u64)?;
                v = v.transpose();
                continue;
            }
            let Some((op, p)) = [
                (".^", 4),
                ("^", 4),
                (".*", 2),
                ("./", 2),
                ("*", 2),
                ("/", 2),
                ("\\", 2),
                ("+", 1),
                ("-", 1),
            ]
            .into_iter()
            .find(|(op, _)| self.s.starts_with(op)) else {
                break;
            };
            if p < min {
                break;
            }
            self.s = &self.s[op.len()..];
            let rhs = self.expr(p + 1, d + 1, end_scope)?;
            self.charge_binary(&v, op, &rhs)?;
            v = v.binary(op, rhs)?;
        }
        Ok(v)
    }
}
