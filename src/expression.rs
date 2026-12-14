//! Arithmetic is compiled once. Only numeric slots are accessed in the time loop.
use crate::{Result, catalog::Unit, number};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct Slot {
    pub index: usize,
    pub unit: Unit,
}
pub(crate) type Names = BTreeMap<String, Slot>;
#[derive(Debug)]
pub(crate) struct Op {
    pub a: usize,
    pub op: u8,
    pub b: usize,
    pub line: usize,
}
#[derive(Default, Debug)]
pub(crate) struct Program {
    pub initial: Vec<f64>,
    pub ops: Vec<(usize, Op)>,
}

impl Program {
    pub fn push(&mut self, value: f64, unit: Unit) -> Slot {
        let index = self.initial.len();
        self.initial.push(value);
        Slot { index, unit }
    }
    pub fn compile(&mut self, text: &str, names: &Names, line: usize) -> Result<Slot> {
        if !text.is_ascii() || text.len() > 512 {
            return Err("expected an ASCII expression up to 512 bytes".into());
        }
        let mut reader = Reader {
            s: text,
            p: self,
            names,
            line,
        };
        let slot = reader.expr(0, 0)?;
        if !reader.s.trim().is_empty() {
            return Err(format!("unexpected token near {}", reader.s));
        }
        Ok(slot)
    }
    pub fn evaluate(&self, values: &mut [f64]) -> Result<()> {
        for (dst, op) in &self.ops {
            let (x, y) = (values[op.a], values[op.b]);
            let z = match op.op {
                b'+' => x + y,
                b'-' => x - y,
                b'*' => x * y,
                b'/' => x / y,
                _ => unreachable!(),
            };
            if !z.is_finite() {
                return Err(format!(
                    "line {}: division by zero or arithmetic overflow",
                    op.line
                ));
            }
            values[*dst] = z;
        }
        Ok(())
    }
}
struct Reader<'a> {
    s: &'a str,
    p: &'a mut Program,
    names: &'a Names,
    line: usize,
}
impl Reader<'_> {
    fn peek(&mut self) -> u8 {
        self.s = self.s.trim_start();
        self.s.as_bytes().first().copied().unwrap_or(0)
    }
    fn binary(&mut self, a: Slot, op: u8, b: Slot) -> Result<Slot> {
        let dst = self.p.push(0.0, a.unit.combine(b.unit, op)?);
        self.p.ops.push((
            dst.index,
            Op {
                a: a.index,
                op,
                b: b.index,
                line: self.line,
            },
        ));
        Ok(dst)
    }
    fn expr(&mut self, min: u8, depth: usize) -> Result<Slot> {
        if depth > 32 {
            return Err("expression nested too deeply".into());
        }
        let mut lhs = match self.peek() {
            b'(' => {
                self.s = &self.s[1..];
                let value = self.expr(0, depth + 1)?;
                if self.peek() != b')' {
                    return Err("missing ')'".into());
                }
                self.s = &self.s[1..];
                value
            }
            b'-' => {
                self.s = &self.s[1..];
                let arg = self.expr(3, depth + 1)?;
                let minus = self.p.push(-1., Unit([0; 3]));
                self.binary(minus, b'*', arg)?
            }
            b'0'..=b'9' | b'.' => {
                let mut len = 0;
                for (i, b) in self.s.bytes().enumerate() {
                    if !(b.is_ascii_digit()
                        || matches!(b, b'.' | b'e' | b'E')
                        || (matches!(b, b'+' | b'-')
                            && i > 0
                            && matches!(self.s.as_bytes()[i - 1], b'e' | b'E')))
                    {
                        break;
                    }
                    len += 1;
                }
                let n = number(&self.s[..len])?;
                self.s = &self.s[len..];
                self.p.push(n, Unit([0; 3]))
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let len = self
                    .s
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    .count();
                let name = &self.s[..len];
                self.s = &self.s[len..];
                *self
                    .names
                    .get(name)
                    .ok_or_else(|| format!("unknown or forward reference {name}"))?
            }
            _ => return Err("expected number, variable or '('".into()),
        };
        loop {
            let op = self.peek();
            let priority = match op {
                b'+' | b'-' => 1,
                b'*' | b'/' => 2,
                _ => break,
            };
            if priority < min {
                break;
            }
            self.s = &self.s[1..];
            let rhs = self.expr(priority + 1, depth + 1)?;
            lhs = self.binary(lhs, op, rhs)?;
        }
        Ok(lhs)
    }
}
