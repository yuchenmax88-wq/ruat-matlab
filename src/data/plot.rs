//! Dependency-free 2-D curves and 3-D perspective surface for small projections.
use super::{Cell, Origin, Projection, TimeAxis};
use std::io::{self, Write};

pub const MAX_VIEW_CELLS: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlotOptions {
    pub show_surface_ticks: bool,
    /// Max displayed decimal places (0..=9); never rounds source or projection data.
    pub precision: usize,
}

impl Default for PlotOptions {
    fn default() -> Self {
        Self {
            show_surface_ticks: true,
            precision: 4,
        }
    }
}

#[derive(Clone, Copy)]
struct Range {
    low: f64,
    high: f64,
}

impl Range {
    fn unit(self, x: f64) -> f64 {
        if self.low == self.high {
            return 0.5;
        }
        let span = self.high - self.low;
        if span.is_finite() {
            (x - self.low) / span
        } else {
            (x * 0.5 - self.low * 0.5) / (self.high * 0.5 - self.low * 0.5)
        }
    }

    fn mid(self) -> f64 {
        self.low * 0.5 + self.high * 0.5
    }
}

fn range(mut values: impl Iterator<Item = f64>) -> Option<Range> {
    let first = values.next()?;
    Some(values.fold(
        Range {
            low: first,
            high: first,
        },
        |axis, v| Range {
            low: axis.low.min(v),
            high: axis.high.max(v),
        },
    ))
}

#[derive(Clone, Copy)]
struct Pixel {
    x: f64,
    y: f64,
    depth: f64,
}

fn perspective(t: f64, distance: f64, value: f64) -> Pixel {
    // Rotate time/distance around the vertical reading axis, then tilt the camera.
    let (sy, cy) = (-0.62_f64).sin_cos();
    let (sp, cp) = (0.54_f64).sin_cos();
    let x = t * cy - distance * sy;
    let y = t * sy + distance * cy;
    let depth = y * cp + value * sp;
    let vertical = value * cp - y * sp;
    let scale = 372. / (3.7 - depth);
    Pixel {
        x: 360. + x * scale,
        y: 186. - vertical * scale,
        depth,
    }
}

fn position(axis: Range, value: f64) -> f64 {
    2. * axis.unit(value) - 1.
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn label(x: f64, precision: usize) -> String {
    if x != 0. && !(1e-4..1e6).contains(&x.abs()) {
        format!("{x:.precision$e}")
    } else {
        let value = format!("{x:.precision$}");
        if value.contains('.') {
            value.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            value
        }
    }
}

fn surface_ticks(out: &mut impl Write, axes: [Range; 3], precision: usize) -> io::Result<()> {
    let [time, _, _] = axes;
    let relative_seconds = (time.high - time.low).is_finite();
    out.write_all(b"<g class=\"surface-ticks\">\n")?;
    for (axis, range) in axes.into_iter().enumerate() {
        let (name, dx, dy, anchor) = match axis {
            0 => ("time", 1., 13., "middle"),
            1 => ("distance", -9., 14., "end"),
            _ => ("reading", -10., -5., "end"),
        };
        for (fraction, value) in [(0., range.low), (0.5, range.mid()), (1., range.high)] {
            if range.low == range.high && fraction != 0.5 {
                continue;
            }
            let norm = 2. * fraction - 1.;
            let mut xyz = [-1.; 3];
            xyz[axis] = norm;
            let p = perspective(xyz[0], xyz[1], xyz[2]);
            let display = if axis == 0 && relative_seconds {
                value - time.low
            } else {
                value
            };
            writeln!(
                out,
                r##"<circle cx="{:.2}" cy="{:.2}" r="1.8" fill="#54696d"/><text data-axis="{name}" data-value="{value}" x="{:.2}" y="{:.2}" text-anchor="{anchor}">{}</text>"##,
                p.x,
                p.y,
                p.x + dx,
                p.y + dy,
                label(display, precision)
            )?;
        }
    }
    out.write_all(b"</g>\n")
}

fn healthy(cell: &Cell) -> bool {
    cell.value.is_some() && cell.origin != Origin::Suspect
}

fn interpolated(cell: &Cell) -> bool {
    matches!(cell.origin, Origin::Linear { .. })
}

fn segment(out: &mut impl Write, a: Pixel, b: Pixel, style: &str, color: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"<line class="{style}" x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{color}"/>"#,
        a.x, a.y, b.x, b.y
    )
}

fn point(
    out: &mut impl Write,
    p: Pixel,
    cell: &Cell,
    time: f64,
    distance: f64,
    unit: &str,
    color: &str,
) -> io::Result<()> {
    let Some(value) = cell.value else {
        return Ok(());
    };
    let origin = match cell.origin {
        Origin::Observed => "observed",
        Origin::Suspect => "suspect",
        Origin::Linear { .. } => "linear",
        _ => return Ok(()),
    };
    let color = match cell.origin {
        Origin::Suspect => "#bd303e",
        Origin::Linear { .. } => "#b56b14",
        _ => color,
    };
    let radius = if cell.origin == Origin::Observed {
        2.5
    } else {
        4.0
    };
    write!(
        out,
        r#"<circle data-origin="{origin}" data-time-s="{time}" data-distance-m="{distance}" cx="{:.2}" cy="{:.2}" r="{radius}" fill="{color}"><title>{distance} m · t={time} s · {value} {unit} · "#,
        p.x, p.y
    )?;
    match cell.origin {
        Origin::Observed => out.write_all("原始读数".as_bytes())?,
        Origin::Suspect => out.write_all("异常标记，原值保留".as_bytes())?,
        Origin::Linear { left_s, right_s } => {
            write!(out, "线性插值，原值为空，来源 t={left_s} s / {right_s} s")?
        }
        _ => (),
    }
    out.write_all(b"</title></circle>\n")
}

const PALETTE: [&str; 8] = [
    "#176078", "#3e6843", "#6540aa", "#4065c0", "#6f4734", "#a9518a", "#497d6c", "#64717c",
];

impl Projection {
    /// Export a self-contained report. The 3-D view uses real perspective of
    /// the time/distance/reading grid, with no triangles across absent or suspect cells.
    pub fn write_html(&self, output: impl Write) -> io::Result<()> {
        self.write_html_with_options(output, PlotOptions::default())
    }

    pub fn write_html_with_options(
        &self,
        mut output: impl Write,
        options: PlotOptions,
    ) -> io::Result<()> {
        let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
        if options.precision > 9 {
            return Err(invalid("plot label precision must be 0..=9"));
        }
        if self.times_s.is_empty() || self.series.is_empty() {
            return Err(invalid("cannot render an empty projection"));
        }
        if self.series.len() > MAX_VIEW_CELLS / self.times_s.len() {
            return Err(invalid(
                "HTML viewer is limited to 8192 projection cells; request fewer instants",
            ));
        }
        if self.times_s.iter().any(|t| !t.is_finite())
            || self.series.iter().any(|s| {
                !s.distance_m.is_finite()
                    || s.cells.len() != self.times_s.len()
                    || s.cells
                        .iter()
                        .any(|c| c.value.is_some_and(|x| !x.is_finite()))
            })
        {
            return Err(invalid("invalid projection coordinates"));
        }
        let time = range(self.times_s.iter().copied()).unwrap();
        let distance = range(self.series.iter().map(|s| s.distance_m)).unwrap();
        let readings = range(
            self.series
                .iter()
                .flat_map(|s| s.cells.iter().filter_map(|c| c.value)),
        );
        let unit = escape(&self.series[0].unit);
        let basis = match self.time_axis {
            TimeAxis::Seconds => "输入时间轴，单位 s",
            TimeAxis::UtcUnixSeconds => "UTC Unix 秒",
        };
        output.write_all(HEADER.as_bytes())?;
        writeln!(
            output,
            "<p>时间基准：{basis}，t₀ = {} s。距离单位：m。读数单位：{unit}。时间刻度默认以距 t₀ 的秒数显示，点的提示保留实际时间。</p>",
            time.low
        )?;
        output.write_all("<p class=\"key\"><span>实线：原始读数</span><span>虚线 / 橙点：线性插值</span><span>红点：异常原值</span><span>断开：缺测或未采样</span></p>".as_bytes())?;
        output.write_all(b"<main>\n")?;
        if let Some(v) = readings {
            self.write_curves(&mut output, time, v, &unit, options.precision)?;
            self.write_surface(&mut output, [time, distance, v], &unit, options)?;
        } else {
            output.write_all("<p>所选时刻没有可绘制的样本。</p>".as_bytes())?;
        }
        output.write_all(b"</main></body></html>\n")
    }

    fn write_curves(
        &self,
        out: &mut impl Write,
        t: Range,
        v: Range,
        unit: &str,
        precision: usize,
    ) -> io::Result<()> {
        let pixel = |time: f64, value: f64| Pixel {
            x: 94. + 602. * t.unit(time),
            y: 298. - 254. * v.unit(value),
            depth: 0.,
        };
        writeln!(
            out,
            "<section><h2>2D 温度 / 读数趋势</h2><svg id=\"curves\" viewBox=\"0 0 744 353\" role=\"img\" aria-label=\"时间与读数曲线\">"
        )?;
        for (fraction, coord) in [(0., v.low), (0.5, v.mid()), (1., v.high)] {
            if v.low == v.high && fraction != 0.5 {
                continue;
            }
            let y = 298. - 254. * fraction;
            writeln!(
                out,
                r##"<line x1="94" x2="696" y1="{y}" y2="{y}" stroke="#d5e4e5"/><text x="86" y="{y}" text-anchor="end">{}</text>"##,
                label(coord, precision)
            )?;
        }
        let relative = t.high - t.low;
        for (fraction, coord) in [(0., t.low), (0.5, t.mid()), (1., t.high)] {
            if t.low == t.high && fraction != 0.5 {
                continue;
            }
            let x = 94. + 602. * fraction;
            let value = if relative.is_finite() {
                coord - t.low
            } else {
                coord
            };
            writeln!(
                out,
                r#"<text x="{x}" y="320" text-anchor="middle"><title>t = {coord} s</title>{}</text>"#,
                label(value, precision)
            )?;
        }
        let time_label = if relative.is_finite() {
            "相对 t₀"
        } else {
            "实际秒"
        };
        writeln!(
            out,
            "<text x=\"395\" y=\"343\" text-anchor=\"middle\">时间 / s（{time_label}）</text><text x=\"102\" y=\"27\">读数 / {unit}</text>"
        )?;
        for (i, series) in self.series.iter().enumerate() {
            let color = PALETTE[i % PALETTE.len()];
            for (j, pair) in series.cells.windows(2).enumerate() {
                if healthy(&pair[0]) && healthy(&pair[1]) {
                    let style = if interpolated(&pair[0]) || interpolated(&pair[1]) {
                        "linear"
                    } else {
                        "trace"
                    };
                    segment(
                        out,
                        pixel(self.times_s[j], pair[0].value.unwrap()),
                        pixel(self.times_s[j + 1], pair[1].value.unwrap()),
                        style,
                        color,
                    )?;
                }
            }
            for (&time, cell) in self.times_s.iter().zip(&series.cells) {
                if let Some(sample) = cell.value {
                    point(
                        out,
                        pixel(time, sample),
                        cell,
                        time,
                        series.distance_m,
                        unit,
                        color,
                    )?;
                }
            }
        }
        out.write_all(b"</svg><ul class=\"sensors\">")?;
        for (i, series) in self.series.iter().enumerate() {
            writeln!(
                out,
                "<li style=\"--sensor:{}\">{} · {} m</li>",
                PALETTE[i % PALETTE.len()],
                escape(&series.name),
                series.distance_m
            )?;
        }
        out.write_all(b"</ul></section>\n")
    }

    fn write_surface(
        &self,
        out: &mut impl Write,
        axes: [Range; 3],
        unit: &str,
        options: PlotOptions,
    ) -> io::Result<()> {
        let [time, distance, value] = axes;
        let to_pixel = |time_s, d, y| {
            perspective(
                position(time, time_s),
                position(distance, d),
                position(value, y),
            )
        };
        let rows = self.series.len();
        let columns = self.times_s.len();
        let at = |r: usize, c: usize| {
            let series = &self.series[r];
            let cell = &series.cells[c];
            cell.value
                .map(|sample| to_pixel(self.times_s[c], series.distance_m, sample))
        };
        let mut faces = Vec::new();
        let mut in_face = vec![false; rows * columns];
        for r in 0..rows - 1 {
            for c in 0..columns - 1 {
                let ids = [(r, c), (r, c + 1), (r + 1, c), (r + 1, c + 1)];
                if !ids.iter().all(|&(i, j)| healthy(&self.series[i].cells[j])) {
                    continue;
                }
                for (i, j) in ids {
                    in_face[i * columns + j] = true;
                }
                let [a, b, c, d] = ids.map(|(i, j)| at(i, j).unwrap());
                let estimated = ids
                    .iter()
                    .any(|&(i, j)| interpolated(&self.series[i].cells[j]));
                for points in [[a, b, c], [b, d, c]] {
                    let depth = points[0].depth + points[1].depth + points[2].depth;
                    faces.push((depth, points, estimated));
                }
            }
        }
        faces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let origin = perspective(-1., -1., -1.);
        writeln!(
            out,
            "<section><h2>3D 时空透视曲面</h2><svg id=\"surface\" viewBox=\"0 0 744 405\" role=\"img\" aria-label=\"时间距离与读数透视曲面\">"
        )?;
        for (edge, name) in [
            (perspective(1., -1., -1.), "时间 / s"),
            (perspective(-1., 1., -1.), "距离 / m"),
            (perspective(-1., -1., 1.), "读数"),
        ] {
            segment(out, origin, edge, "axis", "#54696d")?;
            writeln!(
                out,
                r#"<text x="{:.2}" y="{:.2}">{name}</text>"#,
                edge.x + 4.,
                edge.y - 5.
            )?;
        }
        for &(_, [a, b, c], estimated) in &faces {
            let style = if estimated {
                "estimate-face"
            } else {
                "measured-face"
            };
            writeln!(
                out,
                r#"<polygon class="{style}" points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}"/>"#,
                a.x, a.y, b.x, b.y, c.x, c.y
            )?;
        }
        if faces.is_empty() {
            // With only one complete row/trace, still show its projected geometry.
            for (r, series) in self.series.iter().enumerate() {
                for (c, pair) in series.cells.windows(2).enumerate() {
                    if healthy(&pair[0]) && healthy(&pair[1]) {
                        let style = if interpolated(&pair[0]) || interpolated(&pair[1]) {
                            "linear"
                        } else {
                            "trace"
                        };
                        segment(
                            out,
                            at(r, c).unwrap(),
                            at(r, c + 1).unwrap(),
                            style,
                            PALETTE[r % PALETTE.len()],
                        )?;
                    }
                }
            }
        }
        for (r, series) in self.series.iter().enumerate() {
            for (c, cell) in series.cells.iter().enumerate() {
                if (!in_face[r * columns + c] || cell.origin != Origin::Observed)
                    && let Some(p) = at(r, c)
                {
                    point(
                        out,
                        p,
                        cell,
                        self.times_s[c],
                        series.distance_m,
                        unit,
                        PALETTE[r % PALETTE.len()],
                    )?;
                }
            }
        }
        if options.show_surface_ticks {
            surface_ticks(out, axes, options.precision)?;
        }
        out.write_all(b"</svg>")?;
        writeln!(
            out,
            "<p>距离 {}–{} m，读数 {}–{} {unit}。三个坐标轴独立缩放；三角面只连接相邻的完整单元，橙色面含投影值。</p>",
            distance.low,
            distance.high,
            label(value.low, options.precision),
            label(value.high, options.precision)
        )?;
        if faces.is_empty() {
            out.write_all("<p>没有完整的相邻网格，未绘制连续曲面。</p>".as_bytes())?;
        }
        out.write_all(b"</section>\n")
    }
}

const HEADER: &str = r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>RUAT 光纤读数</title><style>
:root{color:#172b30;background:#eff5f3;font-family:system-ui,sans-serif}body{max-width:1200px;margin:auto;padding:24px}h1{margin:0;font-size:1.8rem}p{line-height:1.6}main{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,440px),1fr));gap:18px}section{background:#fff;padding:16px;border:1px solid #d5e4e5;border-radius:12px}svg{display:block;width:100%;height:auto}svg text{fill:#384d51;font:12px system-ui,sans-serif}.trace,.axis{stroke-width:1.7}.linear{stroke-width:1.7;stroke-dasharray:5 4}.measured-face{fill:#76bcb4;stroke:#356f70;stroke-width:.8;fill-opacity:.76}.estimate-face{fill:#edb775;stroke:#a75f1e;stroke-width:1;stroke-dasharray:3 2;fill-opacity:.65}.key,.sensors{display:flex;flex-wrap:wrap;gap:12px}.key span{border:1px solid #c3d9d5;padding:3px 8px;border-radius:6px}.sensors{list-style:none;padding:0}.sensors li{border-left:5px solid var(--sensor);padding-left:5px}
</style></head><body><h1>RUAT 光纤读数</h1>
"#;
