//! A real array needs no imaginary allocation. Complex arrays keep two equal shapes.
//! Conversion into the real solver is always explicit.
use crate::{Matrix, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Complex64 {
    pub re: f64,
    pub im: f64,
}

impl Complex64 {
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
    pub fn angle(self) -> f64 {
        self.im.atan2(self.re)
    }

    /// Normalize the divisor before squaring. Divide the numerator first for
    /// large divisors so (MAX + i MAX)/(MAX + i MAX) remains representable.
    pub fn checked_div(self, other: Self) -> Result<Self> {
        let scale = other.re.abs().max(other.im.abs());
        if scale == 0. {
            return Err("complex division by zero".into());
        }
        let c = other.re / scale;
        let d = other.im / scale;
        let norm = c * c + d * d;
        let (a, b, den) = if scale >= 1. || self.re.abs().max(self.im.abs()) <= scale * 1e100 {
            (self.re / scale, self.im / scale, norm)
        } else {
            (self.re / norm, self.im / norm, scale)
        };
        let re = (a * c + b * d) / den;
        let im = (b * c - a * d) / den;
        if !re.is_finite() || !im.is_finite() {
            return Err("non-finite complex quotient".into());
        }
        Ok(Self { re, im })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Numeric {
    re: Matrix,
    im: Option<Matrix>,
}

impl From<Matrix> for Numeric {
    fn from(re: Matrix) -> Self {
        Self { re, im: None }
    }
}

impl Numeric {
    pub fn complex(re: Matrix, im: Matrix) -> Result<Self> {
        if re.dims() != im.dims() {
            return Err("real and imaginary shapes differ".into());
        }
        if re
            .values()
            .iter()
            .chain(im.values())
            .any(|v| !v.is_finite())
        {
            return Err("non-finite complex entry".into());
        }
        Ok(Self { re, im: Some(im) })
    }
    pub fn real(&self) -> &Matrix {
        &self.re
    }
    pub fn imaginary(&self) -> Option<&Matrix> {
        self.im.as_ref()
    }
    pub fn as_real(&self) -> Result<&Matrix> {
        if self.im.is_some() {
            return Err("expected real value; use real, imag or abs".into());
        }
        Ok(&self.re)
    }
    pub fn into_real(self) -> Result<Matrix> {
        self.as_real()?;
        Ok(self.re)
    }
    pub fn dims(&self) -> (usize, usize) {
        self.re.dims()
    }
    pub fn scalar(&self) -> Result<f64> {
        self.as_real()?.scalar()
    }
    pub(crate) fn storage(&self) -> usize {
        self.re.values().len() * if self.im.is_some() { 2 } else { 1 }
    }
    pub(crate) fn selection(&self, idx: &[Option<usize>]) -> Result<Self> {
        Ok(Self {
            re: self.re.selection(idx)?,
            im: self.im.as_ref().map(|m| m.selection(idx)).transpose()?,
        })
    }
    pub(crate) fn transpose(&self) -> Self {
        Self {
            re: self.re.transpose(),
            im: self.im.as_ref().map(Matrix::transpose),
        }
    }
    pub(crate) fn conjugate(mut self) -> Result<Self> {
        self.im = self.im.map(|m| m.map(|x| -x)).transpose()?;
        Ok(self)
    }
    fn at(&self, i: usize) -> Complex64 {
        let i = if self.dims() == (1, 1) { 0 } else { i };
        Complex64 {
            re: self.re.values()[i],
            im: self.im.as_ref().map_or(0., |m| m.values()[i]),
        }
    }
    fn parts(self) -> Result<(Matrix, Matrix)> {
        let (r, c) = self.dims();
        let im = match self.im {
            Some(m) => m,
            None => Matrix::fill(r, c, 0.)?,
        };
        Ok((self.re, im))
    }
    fn from_fn(
        shape: (usize, usize),
        mut f: impl FnMut(usize) -> Result<Complex64>,
    ) -> Result<Self> {
        let (r, c) = shape;
        let mut re = Vec::with_capacity(r * c);
        let mut im = Vec::with_capacity(r * c);
        for k in 0..r * c {
            let z = f(k)?;
            re.push(z.re);
            im.push(z.im)
        }
        Self::complex(Matrix::new(r, c, re)?, Matrix::new(r, c, im)?)
    }
    pub(crate) fn unary(self, name: &str) -> Result<Self> {
        let (r, c) = self.dims();
        match name {
            "real" => Ok(self.re.into()),
            "imag" => Ok(self.parts()?.1.into()),
            "conj" => self.conjugate(),
            "transpose" => Ok(self.transpose()),
            "abs" | "angle" => {
                let values = (0..r * c)
                    .map(|i| {
                        let z = self.at(i);
                        if name == "abs" { z.abs() } else { z.angle() }
                    })
                    .collect();
                Ok(Matrix::new(r, c, values)?.into())
            }
            "norm" if r == 1 || c == 1 => {
                let n = (0..r * c).fold(0f64, |acc, i| acc.hypot(self.at(i).abs()));
                Ok(Matrix::fill(1, 1, n)?.into())
            }
            "sqrt" | "log" => Self::from_fn((r, c), |i| {
                let z = self.at(i);
                let scale = z.re.abs().max(z.im.abs());
                if scale == 0. {
                    if name == "log" {
                        return Err("complex logarithm of zero".into());
                    }
                    return Ok(z);
                }
                let (a, b) = (z.re / scale, z.im / scale);
                if name == "log" {
                    return Ok(Complex64 {
                        re: scale.ln() + a.hypot(b).ln(),
                        im: z.angle(),
                    });
                }
                let t = scale.sqrt() * ((a.hypot(b) + a.abs()) / 2.).sqrt();
                Ok(if z.re >= 0. {
                    Complex64 {
                        re: t,
                        im: z.im / (2. * t),
                    }
                } else {
                    Complex64 {
                        re: z.im.abs() / (2. * t),
                        im: t.copysign(z.im),
                    }
                })
            }),
            "exp" | "sin" | "cos" => Self::from_fn((r, c), |i| {
                let Complex64 { re: a, im: b } = self.at(i);
                Ok(match name {
                    "exp" => Complex64 {
                        re: a.exp() * b.cos(),
                        im: a.exp() * b.sin(),
                    },
                    "sin" => Complex64 {
                        re: a.sin() * b.cosh(),
                        im: a.cos() * b.sinh(),
                    },
                    _ => Complex64 {
                        re: a.cos() * b.cosh(),
                        im: -a.sin() * b.sinh(),
                    },
                })
            }),
            "sum" | "mean" => {
                let (a, b) = self.parts()?;
                Self::complex(
                    crate::array::real_function(name, vec![a])?,
                    crate::array::real_function(name, vec![b])?,
                )
            }
            "size" | "numel" => Ok(crate::array::real_function(name, vec![self.re])?.into()),
            _ => Err(format!("unsupported complex operation {name}")),
        }
    }
    pub fn binary(self, op: &str, rhs: Self) -> Result<Self> {
        if self.im.is_none() && rhs.im.is_none() {
            return Ok(self.re.binary(op, rhs.re)?.into());
        }
        let a = self.dims();
        let b = rhs.dims();
        if matches!(op, "^" | ".^") {
            return self.power(op == "^", rhs.scalar()?);
        }
        if op == "\\" {
            if a == (1, 1) {
                return rhs.binary("./", self);
            }
            return self.solve(rhs);
        }
        if op == "*" && a != (1, 1) && b != (1, 1) {
            let (ar, ai) = self.parts()?;
            let (br, bi) = rhs.parts()?;
            let re = ar.product(&br)?.binary("-", ai.product(&bi)?)?;
            let im = ar.product(&bi)?.binary("+", ai.product(&br)?)?;
            return Self::complex(re, im);
        }
        if op == "/" && b != (1, 1) {
            return Err("use ./ for element-wise division".into());
        }
        if a != b && a != (1, 1) && b != (1, 1) {
            return Err("complex shape mismatch".into());
        }
        Self::from_fn(if a == (1, 1) { b } else { a }, |i| {
            let x = self.at(i);
            let y = rhs.at(i);
            Ok(match op {
                "+" => Complex64 {
                    re: x.re + y.re,
                    im: x.im + y.im,
                },
                "-" => Complex64 {
                    re: x.re - y.re,
                    im: x.im - y.im,
                },
                "*" | ".*" => Complex64 {
                    re: x.re * y.re - x.im * y.im,
                    im: x.re * y.im + x.im * y.re,
                },
                "/" | "./" => x.checked_div(y)?,
                _ => return Err(format!("unsupported complex operator {op}")),
            })
        })
    }

    fn power(self, matrix: bool, exponent: f64) -> Result<Self> {
        let (r, c) = self.dims();
        if (matrix && r != c) || exponent.fract() != 0. || exponent.abs() > 1024. {
            return Err("complex power needs integer -1024..1024 and square base for ^".into());
        }
        let mut identity = Matrix::fill(r, c, if matrix { 0. } else { 1. })?;
        if matrix {
            for i in 0..r {
                identity[(i, i)] = 1.
            }
        }
        let mut out = Self::complex(identity, Matrix::fill(r, c, 0.)?)?;
        let op = if matrix { "*" } else { ".*" };
        let mut base = if exponent >= 0. {
            self
        } else if matrix {
            self.binary("\\", out.clone())?
        } else {
            out.clone().binary("./", self)?
        };
        let mut times = exponent.abs() as usize;
        while times > 0 {
            if times % 2 == 1 {
                out = out.binary(op, base.clone())?
            }
            times /= 2;
            if times > 0 {
                base = base.clone().binary(op, base)?
            }
        }
        Ok(out)
    }
    /// Solve the equivalent real block system [Re A, -Im A; Im A, Re A].
    /// Both square and full-rank tall systems use the existing checked solvers.
    fn solve(self, b: Self) -> Result<Self> {
        let (m, n) = self.dims();
        let (r, p) = b.dims();
        if r != m {
            return Err("complex solve: row mismatch".into());
        }
        let mut matrix = Matrix::fill(2 * m, 2 * n, 0.)?;
        let mut rhs = Matrix::fill(2 * m, p, 0.)?;
        for i in 0..m {
            for j in 0..n {
                let z = self.at(i * n + j);
                matrix[(i, j)] = z.re;
                matrix[(m + i, n + j)] = z.re;
                matrix[(i, n + j)] = -z.im;
                matrix[(m + i, j)] = z.im;
            }
            for j in 0..p {
                let z = b.at(i * p + j);
                rhs[(i, j)] = z.re;
                rhs[(m + i, j)] = z.im;
            }
        }
        let x = matrix.solve(&rhs)?;
        let (re, im) = x.values().split_at(n * p);
        Self::complex(
            Matrix::new(n, p, re.to_vec())?,
            Matrix::new(n, p, im.to_vec())?,
        )
    }
}
