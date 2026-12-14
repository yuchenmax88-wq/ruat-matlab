//! Finite real matrices. Script indexing is 1-based and follows column order.
//! Row-major internal storage allows contiguous row operations.
use crate::limits::LINEAR_WORK as WORK;
pub(crate) use crate::limits::MATRIX_ELEMENTS as LIMIT;
use crate::{Result, number};
use std::ops::{Index, IndexMut};

#[derive(Clone, Debug, PartialEq)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}
impl Index<(usize, usize)> for Matrix {
    type Output = f64;
    fn index(&self, (r, c): (usize, usize)) -> &f64 {
        assert!(r < self.rows && c < self.cols);
        &self.data[r * self.cols + c]
    }
}
impl IndexMut<(usize, usize)> for Matrix {
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut f64 {
        assert!(r < self.rows && c < self.cols);
        &mut self.data[r * self.cols + c]
    }
}

impl Matrix {
    fn size(rows: usize, cols: usize) -> Result<usize> {
        rows.checked_mul(cols)
            .filter(|n| (1..=LIMIT).contains(n))
            .ok_or_else(|| "expected 1..100000 elements".into())
    }
    fn finite(self) -> Result<Self> {
        if self.data.iter().all(|x| x.is_finite()) {
            Ok(self)
        } else {
            Err("non-finite value: check domain, scale and division by zero".into())
        }
    }
    pub fn new(rows: usize, cols: usize, data: Vec<f64>) -> Result<Self> {
        if Self::size(rows, cols)? != data.len() {
            return Err("incorrect element count".into());
        }
        Self { rows, cols, data }.finite()
    }
    pub(crate) fn fill(rows: usize, cols: usize, value: f64) -> Result<Self> {
        Self::new(rows, cols, vec![value; Self::size(rows, cols)?])
    }
    /// Keep both dimensions even for scalars and vectors.
    pub fn kind(&self) -> &'static str {
        match self.dims() {
            (1, 1) => "scalar",
            (1, _) | (_, 1) => "vector",
            _ => "matrix",
        }
    }
    pub fn dims(&self) -> (usize, usize) {
        (self.rows, self.cols)
    }
    pub fn values(&self) -> &[f64] {
        &self.data
    }
    pub fn scalar(&self) -> Result<f64> {
        if self.data.len() == 1 {
            Ok(self.data[0])
        } else {
            Err("expected scalar".into())
        }
    }
    pub fn csv(&self) -> String {
        let mut s = String::new();
        for row in self.data.chunks(self.cols) {
            for (i, x) in row.iter().enumerate() {
                if i != 0 {
                    s.push(',')
                }
                s.push_str(&x.to_string())
            }
            s.push('\n')
        }
        s
    }
    pub fn from_csv(text: &str) -> Result<Self> {
        let mut cols = 0;
        let mut data = Vec::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let start = data.len();
            for item in line.split(',') {
                if data.len() >= LIMIT {
                    return Err("CSV too large".into());
                }
                data.push(number(item.trim()).map_err(|e| format!("CSV row {}: {e}", i + 1))?);
            }
            if i == 0 {
                cols = data.len()
            }
            if data.len() - start != cols {
                return Err(format!("ragged CSV row {}", i + 1));
            }
        }
        if cols == 0 {
            return Err("empty CSV".into());
        }
        Self::new(data.len() / cols, cols, data)
    }
    pub fn transpose(&self) -> Self {
        let mut m = self.clone();
        for i in 0..self.rows {
            for j in 0..self.cols {
                m.data[j * self.rows + i] = self[(i, j)]
            }
        }
        std::mem::swap(&mut m.rows, &mut m.cols);
        m
    }
    pub(crate) fn selection(&self, indices: &[Option<usize>]) -> Result<Self> {
        let len = self.data.len();
        match indices {
            [Some(n)] if (1..=len).contains(n) => {
                Self::fill(1, 1, self[((n - 1) % self.rows, (n - 1) / self.rows)])
            }
            [None] => Self::new(len, 1, self.transpose().data),
            [Some(r), Some(c)] if (1..=self.rows).contains(r) && (1..=self.cols).contains(c) => {
                Self::fill(1, 1, self[(r - 1, c - 1)])
            }
            [None, Some(c)] if (1..=self.cols).contains(c) => Self::new(
                self.rows,
                1,
                (0..self.rows).map(|i| self[(i, c - 1)]).collect(),
            ),
            [Some(r), None] if (1..=self.rows).contains(r) => Self::new(
                1,
                self.cols,
                self.data[(r - 1) * self.cols..r * self.cols].to_vec(),
            ),
            [None, None] => Ok(self.clone()),
            _ => Err("index out of range (1-based)".into()),
        }
    }
    pub(crate) fn map(mut self, f: impl Fn(f64) -> f64) -> Result<Self> {
        for v in &mut self.data {
            *v = f(*v)
        }
        self.finite()
    }
    pub fn power(&self, exponent: f64) -> Result<Self> {
        if let Ok(x) = self.scalar() {
            return Self::fill(1, 1, x.powf(exponent));
        }
        if self.rows != self.cols || exponent.fract() != 0. || exponent.abs() > 1024. {
            return Err("matrix ^ needs square base and integer exponent in -1024..1024".into());
        }
        let mut times = exponent.abs() as usize;
        let mut out = Self::fill(self.rows, self.rows, 0.)?;
        for i in 0..self.rows {
            out[(i, i)] = 1.
        }
        let mut base = if exponent < 0. {
            self.solve(&out)?
        } else {
            self.clone()
        };
        while times > 0 {
            if times % 2 == 1 {
                out = out.product(&base)?
            }
            times /= 2;
            if times > 0 {
                base = base.product(&base)?
            }
        }
        Ok(out)
    }
    pub(crate) fn binary(self, op: &str, rhs: Self) -> Result<Self> {
        if op == "\\" {
            return self.solve(&rhs);
        }
        if op == "^" {
            return self.power(rhs.scalar()?);
        }
        let a = self.data.len() == 1;
        let b = rhs.data.len() == 1;
        if op == "*" && !a && !b {
            return self.product(&rhs);
        }
        if op == "/" && !b {
            return Err("matrix right division unavailable; use ./ or solve with \\".into());
        }
        if !(a || b || self.dims() == rhs.dims()) {
            return Err("element-wise shape mismatch".into());
        }
        let (m, n) = if a { rhs.dims() } else { self.dims() };
        let mut result = Vec::with_capacity(m * n);
        for i in 0..m * n {
            let x = self.data[if a { 0 } else { i }];
            let y = rhs.data[if b { 0 } else { i }];
            result.push(match op {
                "+" => x + y,
                "-" => x - y,
                "*" | ".*" => x * y,
                "/" | "./" => x / y,
                ".^" => x.powf(y),
                _ => return Err("unsupported operator".into()),
            })
        }
        Self::new(m, n, result)
    }
    pub fn product(&self, b: &Self) -> Result<Self> {
        if self.cols != b.rows {
            return Err("matrix multiplication: inner dimensions differ".into());
        }
        let mut c = Self::fill(self.rows, b.cols, 0.)?;
        if c.data.len() > WORK / self.cols {
            return Err("product work limit".into());
        }
        for i in 0..self.rows {
            for k in 0..self.cols {
                let v = self[(i, k)];
                for j in 0..b.cols {
                    c[(i, j)] += v * b[(k, j)];
                }
            }
        }
        c.finite()
    }
    /// Solve AX=B, or minimize ||AX-B|| for tall full-column-rank A.
    pub fn solve(&self, rhs: &Self) -> Result<Self> {
        if let Ok(x) = self.scalar() {
            return rhs.clone().map(|y| y / x);
        }
        let (m, n) = self.dims();
        let p = rhs.cols;
        if rhs.rows != m {
            return Err("solve: A and B need the same row count".into());
        }
        if n > m {
            return Err("underdetermined solve unsupported".into());
        }
        if m * n > WORK / (n + p) {
            return Err("solve work limit".into());
        }
        // A single scale preserves the least squares objective, including row weights.
        let scale = self.data.iter().copied().map(f64::abs).fold(0., f64::max);
        if scale == 0. {
            return Err("singular zero matrix".into());
        }
        let mut a = self.clone().map(|x| x / scale)?;
        let mut b = rhs.clone().map(|x| x / scale)?;
        let eps = 16. * f64::EPSILON * (m as f64);
        for k in 0..n {
            if m == n {
                let mut pivot = k;
                for i in k + 1..m {
                    if a[(i, k)].abs() > a[(pivot, k)].abs() {
                        pivot = i
                    }
                }
                if a[(pivot, k)].abs() <= eps {
                    return Err(format!("singular or near-singular column {}", k + 1));
                }
                if pivot != k {
                    for j in k..n {
                        a.data.swap(k * n + j, pivot * n + j)
                    }
                    for j in 0..p {
                        b.data.swap(k * p + j, pivot * p + j)
                    }
                }
                for i in k + 1..m {
                    let factor = a[(i, k)] / a[(k, k)];
                    for j in k + 1..n {
                        a[(i, j)] -= factor * a[(k, j)]
                    }
                    for j in 0..p {
                        b[(i, j)] -= factor * b[(k, j)]
                    }
                }
            } else {
                // Householder reflection on the active column. Never form A' A or dense Q.
                let mut v: Vec<_> = (k..m).map(|i| a[(i, k)]).collect();
                let norm = v.iter().fold(0f64, |x, y| x.hypot(*y));
                if norm <= eps {
                    return Err(format!("rank deficient or ill-scaled column {}", k + 1));
                }
                v[0] += norm.copysign(v[0]);
                let beta = 2. / v.iter().map(|x| x * x).sum::<f64>();
                for (mat, first) in [(&mut a, k), (&mut b, 0)] {
                    for j in first..mat.cols {
                        let dot = beta * (k..m).map(|i| v[i - k] * mat[(i, j)]).sum::<f64>();
                        for i in k..m {
                            mat[(i, j)] -= dot * v[i - k]
                        }
                    }
                }
            }
        }
        for i in (0..n).rev() {
            for j in 0..p {
                let sum = (i + 1..n).map(|k| a[(i, k)] * b[(k, j)]).sum::<f64>();
                b[(i, j)] = (b[(i, j)] - sum) / a[(i, i)];
            }
        }
        b.data.truncate(n * p);
        Self::new(n, p, b.data)
    }
}
