//! Small numeric script subset. No shell, network, filesystem, dynamic code or user functions.
use crate::{Catalog, Matrix, Result, identifier, matrix::LIMIT, number, report::quote};
use std::collections::BTreeMap;
mod snapshot;

#[derive(Default, Clone, Debug)]
pub struct Workspace {
    vars: BTreeMap<String, Matrix>,
    history: Vec<String>,
}
impl Workspace {
    pub fn variables(&self) -> &BTreeMap<String, Matrix> {
        &self.vars
    }
    pub fn history(&self) -> &[String] {
        &self.history
    }
    pub fn get(&self, name: &str) -> Result<&Matrix> {
        self.vars
            .get(name)
            .ok_or_else(|| format!("unknown variable {name}"))
    }
    pub fn insert(&mut self, key: &str, val: Matrix) -> Result<()> {
        if !identifier(key) {
            return Err(format!("invalid name {key}"));
        }
        if val.values().iter().any(|v| !v.is_finite()) {
            return Err("non-finite workspace value".into());
        }
        let used: usize = self
            .vars
            .iter()
            .filter(|(k, _)| *k != key)
            .map(|(_, m)| m.values().len())
            .sum();
        if used + val.values().len() > 2 * LIMIT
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
        for (i, raw) in src.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.split('%').next().unwrap_or("").trim();
            let mut brackets = 0i32;
            let mut start = 0;
            for (pos, ch) in line.char_indices().chain([(line.len(), '\n')]) {
                match ch {
                    '[' => brackets += 1,
                    ']' => brackets -= 1,
                    ';' if brackets != 0 => continue,
                    ';' | '\n' => {
                        let stmt = line[start..pos].trim();
                        start = pos + 1;
                        if stmt.is_empty() {
                            continue;
                        }
                        count += 1;
                        if count > 512 {
                            return Err("script exceeds 512 statements".into());
                        }
                        let name = next
                            .statement(stmt)
                            .map_err(|e| format!("line {}: {e}", i + 1))?;
                        if ch != ';' {
                            let v = next.get(&name)?;
                            let msg = if v.values().len() > 64 {
                                format!("{:?}", v.dims())
                            } else {
                                v.csv()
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
    fn statement(&mut self, stmt: &str) -> Result<String> {
        if !stmt.is_ascii() || stmt.len() > 8192 {
            return Err("expression must be ASCII up to 8192 bytes".into());
        }
        let (name, expr) = stmt
            .split_once('=')
            .map_or(("ans", stmt), |(k, v)| (k.trim(), v));
        let mut parser = Parser { s: expr, ws: self };
        let result = parser.expr(0, 0)?;
        if !parser.s.trim().is_empty() {
            return Err(format!("unexpected token near {}", parser.s));
        }
        self.insert(name, result)?;
        Ok(name.into())
    }
    pub fn bind(&self, db: &mut Catalog, id: &str, name: &str) -> Result<()> {
        let x = self.get(name)?.scalar()?;
        let item =
            db.0.get_mut(id)
                .ok_or_else(|| format!("unknown catalog ID {id}"))?;
        crate::catalog::validate_value(&item.symbol, x).map_err(|e| format!("{id} {e}"))?;
        item.value = x;
        item.source = format!("workspace/{name}");
        Ok(())
    }
    pub fn json(&self) -> String {
        let list = self
            .vars
            .iter()
            .map(|(key, m)| {
                let data = m
                    .values()
                    .iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                let (rows, cols) = m.dims();
                format!(
                    r#"{}:{{"rows":{rows},"cols":{cols},"data":[{data}],"kind":"{}"}}"#,
                    quote(key),
                    m.kind()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"{{"schema":1,"status":"computed","layout":"row-major","variables":{{{list}}}}}"#)
    }
}

fn scalar(v: f64) -> Result<Matrix> {
    Matrix::fill(1, 1, v)
}
fn positive(x: f64) -> Result<usize> {
    if !(1.0..=LIMIT as f64).contains(&x) || x.fract() != 0.0 {
        return Err("expected integer in 1..100000".into());
    }
    Ok(x as usize)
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
fn function(name: &str, mut args: Vec<Matrix>) -> Result<Matrix> {
    if name == "linspace" && args.len() == 3 {
        let (a, b, n) = (
            args[0].scalar()?,
            args[1].scalar()?,
            positive(args[2].scalar()?)?,
        );
        if n == 1 {
            return scalar(b);
        }
        return Matrix::new(
            1,
            n,
            (0..n)
                .map(|i| {
                    let f = i as f64 / (n - 1) as f64;
                    (1. - f) * a + f * b
                })
                .collect(),
        );
    }
    if matches!(name, "eye" | "ones" | "zeros") && (1..=2).contains(&args.len()) {
        let r = positive(args[0].scalar()?)?;
        let c = if args.len() == 1 {
            r
        } else {
            positive(args[1].scalar()?)?
        };
        let mut m = Matrix::fill(r, c, if name == "ones" { 1. } else { 0. })?;
        if name == "eye" {
            for k in 0..r.min(c) {
                m[(k, k)] = 1.
            }
        }
        return Ok(m);
    }
    if args.len() != 1 {
        return Err(format!("unsupported function or argument count: {name}"));
    }
    let m = args.remove(0);
    let (r, c) = m.dims();
    match name {
        "sin" => m.map(f64::sin),
        "cos" => m.map(f64::cos),
        "exp" => m.map(f64::exp),
        "log" => m.map(f64::ln),
        "sqrt" => m.map(f64::sqrt),
        "abs" => m.map(f64::abs),
        "transpose" => Ok(m.transpose()),
        "inv" => m.power(-1.),
        "size" => Matrix::new(1, 2, vec![r as f64, c as f64]),
        "numel" => scalar((r * c) as f64),
        "sum" | "mean" => {
            let div = if name == "mean" {
                if r == 1 { c } else { r }
            } else {
                1
            } as f64;
            if r == 1 {
                return scalar(m.values().iter().sum::<f64>() / div);
            }
            Matrix::new(
                1,
                c,
                (0..c)
                    .map(|j| (0..r).map(|i| m[(i, j)]).sum::<f64>() / div)
                    .collect(),
            )
        }
        "norm" if r == 1 || c == 1 => scalar(m.values().iter().fold(0f64, |x, y| x.hypot(*y))),
        _ => Err(format!("unsupported function or shape: {name}")),
    }
}

struct Parser<'a> {
    s: &'a str,
    ws: &'a Workspace,
}
impl Parser<'_> {
    fn eat(&mut self, token: &str) -> bool {
        self.s = self.s.trim_start();
        if let Some(rest) = self.s.strip_prefix(token) {
            self.s = rest;
            true
        } else {
            false
        }
    }
    fn expr(&mut self, min: u8, d: usize) -> Result<Matrix> {
        if d > 32 {
            return Err("nesting limit".into());
        }
        let mut v = if self.eat("(") {
            let value = self.expr(0, d + 1)?;
            if !self.eat(")") {
                return Err("missing ')'".into());
            }
            value
        } else if self.eat("[") {
            let (body, rest) = self.s.split_once(']').ok_or("missing ']'")?;
            self.s = rest;
            literal(body)?
        } else if self.eat("-") {
            self.expr(3, d + 1)?.map(|x| -x)?
        } else if self.eat("+") {
            self.expr(3, d + 1)?
        } else if self.s.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
            let len = self
                .s
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            let key = &self.s[..len];
            self.s = &self.s[len..];
            if self.eat("(") {
                let mut args = Vec::new();
                let mut idx = Vec::new();
                let variable = self.ws.vars.get(key);
                loop {
                    if variable.is_some() && self.eat(":") {
                        idx.push(None)
                    } else {
                        let arg = self.expr(0, d + 1)?;
                        if variable.is_some() {
                            idx.push(Some(positive(arg.scalar()?)?))
                        } else {
                            args.push(arg)
                        }
                    }
                    if self.eat(")") {
                        break;
                    }
                    if !self.eat(",") || idx.len() > 2 || args.len() >= 3 {
                        return Err("invalid argument list".into());
                    }
                }
                if let Some(m) = variable {
                    m.selection(&idx)?
                } else {
                    function(key, args)?
                }
            } else if key == "pi" && !self.ws.vars.contains_key(key) {
                scalar(std::f64::consts::PI)?
            } else {
                self.ws.get(key)?.clone()
            }
        } else {
            let (raw, rest) = crate::number_prefix(self.s);
            if raw.is_empty() {
                return Err("expected expression".into());
            }
            self.s = rest;
            scalar(number(raw)?)?
        };
        loop {
            if self.eat(".'") || self.eat("'") {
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
            let rhs = self.expr(p + 1, d + 1)?;
            v = v.binary(op, rhs)?;
        }
        Ok(v)
    }
}
