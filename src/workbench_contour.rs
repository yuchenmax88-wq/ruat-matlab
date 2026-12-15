//! Local stdin bridge for a frozen desktop grid. No paths or source reads.
use crate::{mapped_cli, report::quote};
use ruat::{
    Result,
    data::contour::{ContourEndpoint, MAX_CONTOUR_POINTS, contours, parse_contour_level},
};
use std::{
    ffi::OsString,
    io::{BufWriter, Read, Write},
};

const MAX_REQUEST: u64 = 160 * 1024;

fn bits(raw: Option<&str>) -> Result<f64> {
    let raw = raw.ok_or("incomplete contour grid")?;
    if raw.len() != 16 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("contour grid requires fixed binary64 hexadecimal values".into());
    }
    let d =
        f64::from_bits(u64::from_str_radix(raw, 16).map_err(|_| "invalid contour numeric bits")?);
    if !d.is_finite() {
        return Err("contour grid contains a nonfinite value".into());
    }
    Ok(d)
}

fn endpoint(out: &mut impl Write, p: ContourEndpoint) -> std::io::Result<()> {
    write!(
        out,
        r#"[{},{},"{:016x}","{:016x}","{:016x}"]"#,
        p.a,
        p.b,
        p.fraction.to_bits(),
        p.x.to_bits(),
        p.y.to_bits()
    )
}

pub(crate) fn execute(args: &[OsString]) -> Result<u8> {
    let [level] = args else {
        return Err("science-fiber-contour LEVEL (read bounded frozen grid on stdin)".into());
    };
    let text = mapped_cli::text(level)?;
    if text.len() > 64 {
        return Err("contour level text exceeds 64 bytes".into());
    }
    let mut request = String::new();
    std::io::stdin()
        .take(MAX_REQUEST + 1)
        .read_to_string(&mut request)
        .map_err(|e| format!("contour grid input: {e}"))?;
    if request.len() as u64 > MAX_REQUEST {
        return Err("contour grid exceeds 160 KiB".into());
    }
    let level = parse_contour_level(text).map_err(|e| e.to_string())?;
    let mut t = request.split_ascii_whitespace();
    if t.next() != Some("ruat-fiber-contour/1") {
        return Err("invalid frozen contour grid header".into());
    }
    let size = |n: Option<&str>| -> Result<usize> {
        n.and_then(|n| n.parse().ok())
            .ok_or_else(|| "invalid contour grid shape".into())
    };
    let nx = size(t.next())?;
    let ny = size(t.next())?;
    if !(2..=512).contains(&nx) || !(2..=256).contains(&ny) || nx * ny > MAX_CONTOUR_POINTS {
        return Err("contour needs at least 2 × 2 and at most 8192 source cells".into());
    }
    let x: Vec<_> = (0..nx).map(|_| bits(t.next())).collect::<Result<_>>()?;
    let y: Vec<_> = (0..ny).map(|_| bits(t.next())).collect::<Result<_>>()?;
    let v: Vec<_> = (0..nx * ny)
        .map(|_| match t.next() {
            Some("-") => Ok(None),
            value => bits(value).map(Some),
        })
        .collect::<Result<_>>()?;
    if t.next().is_some() {
        return Err("extra frozen contour grid values".into());
    }
    let result = contours(&x, &y, &v, level).map_err(|e| e.to_string())?;
    let mut out = BufWriter::new(std::io::stdout().lock());
    let send = (|| -> std::io::Result<()> {
        write!(
            out,
            r#"{{"schema":"ruat-fiber-contour/1","status":"computed","method":"fixed_a_d_triangles","nx":{},"ny":{},"request":{},"level":"{:016x}","eligible":{},"masked":{},"plateau_triangles":{},"paths":{},"segments":["#,
            nx,
            ny,
            quote(text),
            result.level.to_bits(),
            result.eligible_quads,
            result.masked_quads,
            result.plateau_triangles,
            result.paths
        )?;
        for (i, s) in result.segments.iter().enumerate() {
            if i != 0 {
                out.write_all(b",")?;
            }
            write!(out, "[{},{},{},", s.row, s.column, s.path)?;
            endpoint(&mut out, s.first)?;
            out.write_all(b",")?;
            endpoint(&mut out, s.last)?;
            out.write_all(b"]")?;
        }
        out.write_all(b"]}\n")?;
        out.flush()
    })();
    send.map_err(|e| e.to_string())?;
    Ok(0)
}
