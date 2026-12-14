use ruat::{Interpolation, Result, Waveforms, limits, report::quote, validation::Tolerance};
use std::{ffi::OsString, path::Path};
pub fn execute(args: &[OsString]) -> Result<u8> {
    if args.len() != 5 {
        return Err("see --help for sample and verify".into());
    }
    let read = |i: usize| {
        Waveforms::parse_csv(&super::read(
            Path::new(&args[i]),
            limits::WAVE_BYTES as u64,
        )?)
    };
    let arg = |i: usize| args[i].to_str().ok_or("invalid argument");
    let num = |i: usize| {
        arg(i)?
            .parse::<f64>()
            .map_err(|_| "expected numeric argument")
    };
    let waves = read(1)?;
    if args[0] == "sample" {
        let name = arg(2)?;
        let s = waves.signal(name)?;
        let method = match arg(3)? {
            "linear" => Interpolation::Linear,
            "hold" => Interpolation::Hold,
            _ => return Err("expected linear or hold".into()),
        };
        let time = num(4)?;
        let value = s.sample(time, method)?;
        println!(
            r#"{{"schema":1,"status":"computed","name":{},"unit":{},"time_s":{time},"value":{value}}}"#,
            quote(name),
            quote(s.unit())
        );
        return Ok(0);
    }
    let (abs, rel) = (num(3)?, num(4)?);
    let tol = Tolerance::new(abs, rel)?;
    let report = waves.compare(&read(2)?, tol)?;
    let pass = report.iter().all(|(_, r)| r.failures == 0);
    let rows=report.iter().map(|(name,r)|format!(r#"{{"name":{},"max_abs":{},"rms":{},"worst":{},"failures":{},"first_failure":{}}}"#,quote(name),r.max_abs,r.rms,r.worst,r.failures,r.first_failure.map_or("null".into(),|x|x.to_string()))).collect::<Vec<_>>().join(",");
    println!(
        r#"{{"schema":1,"status":"{}","abs":{abs},"rel":{rel},"channels":[{rows}]}}"#,
        if pass { "pass" } else { "fail" }
    );
    Ok(u8::from(!pass))
}
