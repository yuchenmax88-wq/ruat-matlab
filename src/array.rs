//! Built-in real array operations shared by numeric types and script dispatch.
use crate::{Matrix, Result, limits::MATRIX_ELEMENTS as LIMIT};
pub(crate) fn scalar(v: f64) -> Result<Matrix> {
    Matrix::fill(1, 1, v)
}
pub(crate) fn positive(x: f64) -> Result<usize> {
    if !(1.0..=LIMIT as f64).contains(&x) || x.fract() != 0.0 {
        return Err("expected integer in 1..100000".into());
    }
    Ok(x as usize)
}

pub(crate) fn real_function(name: &str, mut args: Vec<Matrix>) -> Result<Matrix> {
    if matches!(name, "spmv" | "cg") && args.len() == 3 {
        if args[0].dims().1 != 3 {
            return Err("expected triplets [row column value]".into());
        }
        let n = positive(args[1].scalar()?)?;
        let entries = args[0]
            .values()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|e| Ok((positive(e[0])? - 1, positive(e[1])? - 1, e[2])))
            .collect::<Result<Vec<_>>>()?;
        let a = crate::CsrMatrix::from_triplets(n, n, &entries)?;
        if name == "spmv" {
            return a.product(&args[2]);
        }
        let iters = n.min(crate::limits::LINEAR_WORK / (a.nnz() + 6 * n));
        return Ok(a.solve_cg(&args[2], 1e-10, iters)?.solution);
    }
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
