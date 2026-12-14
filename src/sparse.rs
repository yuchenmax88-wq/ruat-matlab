//! Real compressed sparse rows. API indices are zero-based, unlike script triplets.
use crate::{
    Matrix, Result,
    limits::{LINEAR_WORK, MATRIX_ELEMENTS, SPARSE_ENTRIES},
};
#[derive(Clone, Debug)]
pub struct CsrMatrix {
    cols: usize,
    row: Vec<usize>,
    col: Vec<usize>,
    values: Vec<f64>,
}
#[derive(Debug)]
pub struct CgResult {
    pub solution: Matrix,
    pub iterations: usize,
    pub relative_residual: f64,
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn largest(x: &[f64]) -> f64 {
    x.iter().copied().map(f64::abs).fold(0., f64::max)
}
impl CsrMatrix {
    pub fn from_triplets(
        rows: usize,
        cols: usize,
        entries: &[(usize, usize, f64)],
    ) -> Result<Self> {
        if rows.min(cols) == 0 || rows.max(cols) > MATRIX_ELEMENTS || entries.len() > SPARSE_ENTRIES
        {
            return Err("sparse shape or entry limit".into());
        }
        let mut t = entries.to_vec();
        if t.iter()
            .any(|&(r, c, v)| r >= rows || c >= cols || !v.is_finite())
        {
            return Err("invalid sparse triplet".into());
        }
        t.sort_by_key(|&(r, c, _)| (r, c));
        let mut a = Self {
            cols,
            row: vec![0; rows + 1],
            col: vec![],
            values: vec![],
        };
        for group in t.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
            let (r, c, _) = group[0];
            let value = group.iter().map(|e| e.2).sum::<f64>();
            if !value.is_finite() {
                return Err("sparse entry overflow".into());
            }
            if value != 0. {
                a.row[r + 1] += 1;
                a.col.push(c);
                a.values.push(value)
            }
        }
        for r in 0..rows {
            a.row[r + 1] += a.row[r]
        }
        a.col.shrink_to_fit();
        a.values.shrink_to_fit();
        Ok(a)
    }
    pub fn dims(&self) -> (usize, usize) {
        (self.row.len() - 1, self.cols)
    }
    pub fn nnz(&self) -> usize {
        self.values.len()
    }
    /// Buffer capacities, excluding the struct and allocator bookkeeping.
    pub fn storage_bytes(&self) -> usize {
        (self.row.capacity() + self.col.capacity()) * size_of::<usize>()
            + self.values.capacity() * size_of::<f64>()
    }
    fn range(&self, i: usize) -> std::ops::Range<usize> {
        self.row[i]..self.row[i + 1]
    }
    pub fn transpose(&self) -> Self {
        let mut row = vec![0; self.cols + 1];
        for &j in &self.col {
            row[j + 1] += 1
        }
        for j in 0..self.cols {
            row[j + 1] += row[j]
        }
        let mut next = row.clone();
        let mut out = Self {
            cols: self.dims().0,
            row,
            col: vec![0; self.nnz()],
            values: vec![0.; self.nnz()],
        };
        for i in 0..self.dims().0 {
            for k in self.range(i) {
                let j = self.col[k];
                out.col[next[j]] = i;
                out.values[next[j]] = self.values[k];
                next[j] += 1;
            }
        }
        out
    }
    pub fn to_dense(&self) -> Result<Matrix> {
        let mut m = Matrix::fill(self.dims().0, self.cols, 0.)?;
        for i in 0..self.dims().0 {
            for k in self.range(i) {
                m[(i, self.col[k])] = self.values[k]
            }
        }
        Ok(m)
    }
    pub fn product(&self, b: &Matrix) -> Result<Matrix> {
        let (n, p) = b.dims();
        if n != self.cols || self.nnz() > LINEAR_WORK / p {
            return Err("sparse product shape or work limit".into());
        }
        let mut out = Matrix::fill(self.dims().0, p, 0.)?;
        for i in 0..self.dims().0 {
            for k in self.range(i) {
                for j in 0..p {
                    out[(i, j)] += self.values[k] * b[(self.col[k], j)]
                }
            }
        }
        if out.values().iter().any(|v| !v.is_finite()) {
            return Err("sparse product overflow".into());
        }
        Ok(out)
    }
    fn multiply(&self, x: &[f64], out: &mut [f64]) {
        for (i, y) in out.iter_mut().enumerate() {
            *y = self.range(i).map(|k| self.values[k] * x[self.col[k]]).sum()
        }
    }
    /// Conjugate gradient for symmetric positive definite matrices and a single RHS.
    /// Positive curvature is checked on visited directions. This does not certify SPD.
    pub fn solve_cg(&self, b: &Matrix, rtol: f64, max_iter: usize) -> Result<CgResult> {
        let (m, n) = self.dims();
        if m != n
            || b.dims() != (n, 1)
            || !(0. < rtol && rtol < 1.)
            || max_iter == 0
            || max_iter > LINEAR_WORK / (self.nnz() + 6 * n)
        {
            return Err("CG shape, tolerance or work limit".into());
        }
        let mut a = self.transpose();
        if a.row != self.row || a.col != self.col || a.values != self.values {
            return Err("CG requires symmetry".into());
        }
        for i in 0..n {
            if !self
                .range(i)
                .any(|k| self.col[k] == i && self.values[k] > 0.)
            {
                return Err("CG requires positive diagonal".into());
            }
        }
        let mut x = vec![0.; n];
        let bs = largest(b.values());
        if bs == 0. {
            return Ok(CgResult {
                solution: Matrix::new(n, 1, x)?,
                iterations: 0,
                relative_residual: 0.,
            });
        }
        let scale = largest(&a.values);
        for v in &mut a.values {
            *v /= scale
        }
        let mut r = b.values().iter().map(|&x| x / bs).collect::<Vec<_>>();
        let mut p = r.clone();
        let mut ap = vec![0.; n];
        let initial = dot(&r, &r);
        let mut rr = initial;
        for iteration in 1..=max_iter {
            a.multiply(&p, &mut ap);
            let pap = dot(&p, &ap);
            if !pap.is_finite() || pap <= 0. {
                return Err("CG lost positive curvature".into());
            }
            let alpha = rr / pap;
            for i in 0..n {
                x[i] += alpha * p[i];
                r[i] -= alpha * ap[i]
            }
            let next = dot(&r, &r);
            if !next.is_finite() {
                return Err("CG residual overflow".into());
            }
            if next.sqrt() <= rtol * initial.sqrt() {
                for v in &mut x {
                    *v *= bs / scale
                }
                let solution = Matrix::new(n, 1, x)?;
                // Recompute against the original data before reporting convergence.
                self.multiply(solution.values(), &mut ap);
                let rel = ap
                    .iter()
                    .zip(b.values())
                    .fold(0f64, |norm, (v, y)| norm.hypot((v - y) / bs))
                    / initial.sqrt();
                if !rel.is_finite() || rel > rtol {
                    return Err("CG true residual exceeds tolerance".into());
                }
                return Ok(CgResult {
                    solution,
                    iterations: iteration,
                    relative_residual: rel,
                });
            }
            for i in 0..n {
                p[i] = r[i] + (next / rr) * p[i]
            }
            rr = next;
        }
        Err("CG did not converge within iteration limit".into())
    }
}
