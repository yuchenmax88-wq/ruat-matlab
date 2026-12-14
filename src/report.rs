//! Display adapters. Values are finite on successful solver runs.
use crate::Run;
use std::fmt::Write;

pub fn quote(text: &str) -> String {
    let mut s = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\u{0}'..='\u{1f}' => {
                let _ = write!(s, "\\u{:04x}", ch as u32);
            }
            _ => s.push(ch),
        }
    }
    s.push('"');
    s
}
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
impl crate::catalog::Provenance {
    pub(crate) fn json_fields(&self) -> String {
        let mut fields = format!(
            r#","record":{},"review":{},"conditions":{}"#,
            quote(&self.record),
            quote(&self.review),
            quote(&self.conditions)
        );
        if let Some((who, why)) = &self.audit {
            let _ = write!(
                fields,
                r#","reviewer":{},"evidence":{}"#,
                quote(who),
                quote(why)
            );
        }
        fields
    }
}

pub fn json(run: &Run) -> String {
    let checks = run
        .checks
        .iter()
        .map(|v| {
            format!(
                r#"{{"name":{},"sample":{},"expected":{},"actual":{},"abs_tol":{},"pass":{}}}"#,
                quote(&v.name),
                v.sample,
                v.reference,
                v.actual,
                v.tolerance,
                v.passes()
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let parts = run
        .bindings
        .iter()
        .map(|b| {
            let metadata = b
                .provenance
                .as_ref()
                .map(crate::catalog::Provenance::json_fields)
                .unwrap_or_default();
            format!(
                r#"{{"name":{},"id":{},"value":{},"unit":{},"source":{}{metadata}}}"#,
                quote(&b.name),
                quote(&b.id),
                b.value,
                quote(&b.unit),
                quote(&b.source)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"schema":1,"solver":"rk4","status":"{}","dt_s":{},"samples":{},"parameters":[{}],"checks":[{}]}}"#,
        run.status(),
        run.dt,
        run.samples,
        parts,
        checks
    )
}
pub fn csv(run: &Run) -> String {
    let mut s = String::from("time_s");
    for tr in &run.traces {
        let _ = write!(s, ",{}_{}", tr.name, tr.unit);
    }
    s.push('\n');
    for i in 0..run.samples {
        let _ = write!(s, "{}", i as f64 * run.dt);
        for tr in &run.traces {
            let _ = write!(s, ",{}", tr.values[i]);
        }
        s.push('\n')
    }
    s
}

pub fn html(run: &Run, project: &str) -> String {
    let mut s = include_str!("report.html").to_string();
    let (verdict, color) = match run.status() {
        "pass" => ("检查通过", "#007663"),
        "fail" => ("检查失败", "#ba3b12"),
        _ => ("没有设置参考点", "#835215"),
    };
    let title = escape(project);
    let duration = run.dt * (run.samples - 1) as f64;
    let _ = write!(
        s,
        "<header>RUAT 　/　 01　 仿真记录</header><h1>{title}</h1><b style='color:{color}'>{verdict}</b>　RK4　·　{} 个采样点　·　步长 {:.5} ms　·　时长 {:.3} ms",
        run.samples,
        run.dt * 1000.,
        duration * 1000.
    );
    s.push_str("<div class=params>");
    for p in &run.bindings {
        let _ = write!(
            s,
            "<div>{}　{} {} <small>{} · {}</small></div>",
            escape(&p.name),
            p.value,
            escape(&p.unit),
            escape(&p.id),
            escape(&match &p.provenance {
                Some(meta) => format!(
                    "{} [{}] {} ({})",
                    meta.record, meta.review, p.source, meta.conditions
                ),
                None => p.source.clone(),
            })
        );
    }
    s.push_str("</div>");
    for (j, tr) in run.traces.iter().enumerate() {
        let lo = tr.values.iter().copied().fold(0., f64::min);
        let hi = tr.values.iter().copied().fold(0., f64::max);
        let mag = hi.max(-lo);
        let mag = if mag == 0. { 1. } else { mag };
        let (min, max) = if hi == lo {
            (0., 1.)
        } else {
            (lo / mag, hi / mag)
        };
        let x = |i: usize| 90. + 660. * (i as f64 / (run.samples - 1) as f64);
        let y = |n: f64| 211. - 185. * ((n / mag - min) / (max - min));
        let ink = if j % 2 == 0 { "#1464af" } else { "#007966" };
        let _ = write!(
            s,
            "<section><h2>{} <small> / {}</small></h2><svg viewBox='0 0 790 265' aria-label='{}'><g>",
            escape(&tr.name),
            escape(&tr.unit),
            escape(&tr.name)
        );
        for i in 0..=4 {
            let frac = i as f64 / 4.;
            let a = 90. + 660. * frac;
            let b = 211. - 185. * frac;
            let tick = (min * (1. - frac) + max * frac) * mag;
            let _ = write!(
                s,
                "<path d='M90 {b}H750 M{a} 26V211'/><text x='80' y='{}' text-anchor='end'>{tick:.3e}</text><text x='{a}' y='235' text-anchor='middle'>{:.3}</text>",
                b + 4.,
                frac * duration * 1000.
            );
        }
        let _ = write!(
            s,
            "</g><text x='420' y='259' text-anchor='middle'>时间 (ms)</text><polyline stroke='{ink}' fill='none' stroke-width='2.5' points='"
        );
        for (i, &v) in tr.values.iter().enumerate() {
            let _ = write!(s, "{:.2},{:.3} ", x(i), y(v));
        }
        s.push_str("'/>");
        for v in run.checks.iter().filter(|v| v.name == tr.name) {
            let col = if v.passes() { "#087f68" } else { "#cd3a12" };
            let _ = write!(
                s,
                "<circle cx='{}' cy='{}' r='5' stroke='{col}' stroke-width='2' fill='white'/>",
                x(v.sample),
                y(v.actual)
            );
        }
        s.push_str("</svg></section>");
    }
    if !run.checks.is_empty() {
        s.push_str("<section><h2>参考点对照</h2><table><tr><th>信号</th><th>步号</th><th>计算值</th><th>参考值</th><th>绝对误差</th><th>容差</th><th>结果</th></tr>");
        for v in &run.checks {
            let _ = write!(
                s,
                "<tr><td>{}</td><td>{}</td><td>{:.8}</td><td>{:.8}</td><td>{:.3e}</td><td>{:e}</td><td>{}</td></tr>",
                escape(&v.name),
                v.sample,
                v.actual,
                v.reference,
                (v.actual - v.reference).abs(),
                v.tolerance,
                if v.passes() { "通过" } else { "失败" }
            );
        }
        s.push_str("</table></section>")
    }
    s.push_str("<footer>圆点标记受检样本。结论仅适用于工程声明的参考点。波形原始数据见同目录 waveforms.csv。</footer></main></html>");
    s
}
