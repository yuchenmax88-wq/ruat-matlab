//! Multi-channel real samples sharing one strictly increasing time axis (seconds).
use crate::{
    Result, Run, Trace, Unit, identifier, number,
    validation::{Metrics, Tolerance},
};

#[derive(Clone, Copy, Debug)]
pub enum Interpolation {
    Hold,
    Linear,
}
#[derive(Debug)]
pub struct Waveforms {
    time: Vec<f64>,
    channels: Vec<Trace>,
}
pub struct Signal<'a> {
    time: &'a [f64],
    channel: &'a Trace,
}
impl<'a> Signal<'a> {
    pub fn time(&self) -> &'a [f64] {
        self.time
    }
    pub fn values(&self) -> &'a [f64] {
        &self.channel.values
    }
    pub fn unit(&self) -> &'a str {
        &self.channel.unit
    }
    pub fn sample(&self, t: f64, method: Interpolation) -> Result<f64> {
        if !t.is_finite() || t < self.time[0] || t > self.time[self.time.len() - 1] {
            return Err("time outside sampled range".into());
        }
        let i = self.time.partition_point(|&x| x <= t) - 1;
        let y = self.values();
        if self.time[i] == t || matches!(method, Interpolation::Hold) {
            return Ok(y[i]);
        }
        let f = (t - self.time[i]) / (self.time[i + 1] - self.time[i]);
        let value = (1. - f) * y[i] + f * y[i + 1];
        if !value.is_finite() {
            return Err("interpolation overflow".into());
        }
        Ok(value)
    }
    pub fn resample(&self, times: &[f64], method: Interpolation) -> Result<Vec<f64>> {
        validate_times(times)?;
        times.iter().map(|&t| self.sample(t, method)).collect()
    }
    pub fn integral(&self) -> Result<f64> {
        let mut area = 0.;
        for (t, y) in self.time.windows(2).zip(self.values().windows(2)) {
            area += (t[1] - t[0]) * (0.5 * y[0] + 0.5 * y[1]);
        }
        if !area.is_finite() {
            return Err("integral overflow".into());
        }
        Ok(area)
    }
}
fn validate_times(time: &[f64]) -> Result<()> {
    if !(1..=crate::limits::SAMPLES).contains(&time.len())
        || !time[0].is_finite()
        || time
            .windows(2)
            .any(|p| p[1] <= p[0] || !(p[1] - p[0]).is_finite())
    {
        return Err("need finite strictly increasing sample times within limits".into());
    }
    Ok(())
}
impl Waveforms {
    pub fn time(&self) -> &[f64] {
        &self.time
    }
    pub fn channels(&self) -> &[Trace] {
        &self.channels
    }
    /// Export explicit times, including nonuniform sample and event boundaries.
    pub fn csv(&self) -> String {
        use std::fmt::Write;
        let mut s = String::from("time_s");
        for tr in &self.channels {
            let _ = write!(s, ",{}_{}", tr.name, tr.unit);
        }
        s.push('\n');
        for (i, t) in self.time.iter().enumerate() {
            let _ = write!(s, "{t}");
            for tr in &self.channels {
                let _ = write!(s, ",{}", tr.values[i]);
            }
            s.push('\n');
        }
        s
    }
    pub fn new(time: Vec<f64>, channels: Vec<Trace>) -> Result<Self> {
        validate_times(&time)?;
        if !(1..=crate::limits::CHANNELS).contains(&channels.len()) {
            return Err("invalid channel count".into());
        }
        for (i, tr) in channels.iter().enumerate() {
            Unit::parse(&tr.unit)?;
            if !identifier(&tr.name)
                || channels[..i].iter().any(|c| c.name == tr.name)
                || tr.values.len() != time.len()
                || !tr.values.iter().all(|x| x.is_finite())
            {
                return Err(format!("invalid or duplicate channel {}", tr.name));
            }
        }
        Ok(Self { time, channels })
    }
    pub fn from_run(run: &Run) -> Result<Self> {
        if run.samples > crate::limits::SAMPLES
            || run.traces.len() > crate::limits::CHANNELS
            || run.traces.iter().any(|tr| tr.values.len() != run.samples)
        {
            return Err("invalid run shape".into());
        }
        Self::new(
            (0..run.samples).map(|i| i as f64 * run.dt).collect(),
            run.traces.clone(),
        )
    }
    pub fn parse_csv(text: &str) -> Result<Self> {
        if text.len() > crate::limits::WAVE_BYTES {
            return Err("waveform CSV too large".into());
        }
        let mut lines = text.lines();
        let mut header = lines.next().ok_or("missing waveform header")?.split(',');
        if header.next() != Some("time_s") {
            return Err("expected time_s column".into());
        }
        let mut channels = Vec::new();
        for key in header {
            if channels.len() == crate::limits::CHANNELS || key.len() > 145 {
                return Err("invalid waveform header".into());
            }
            let (name, unit) = key.rsplit_once('_').ok_or("expected NAME_UNIT")?;
            channels.push(Trace {
                name: name.into(),
                unit: unit.into(),
                values: Vec::new(),
            })
        }
        let mut time = Vec::new();
        for row in lines {
            if time.len() == crate::limits::SAMPLES {
                return Err("too many samples".into());
            }
            let mut fields = row.split(',');
            let mut next = || {
                let s = fields.next().ok_or("short waveform row")?.trim();
                if s.len() > 350 {
                    return Err("number too long".into());
                }
                number(s)
            };
            time.push(next()?);
            for ch in &mut channels {
                ch.values.push(next()?)
            }
            if fields.next().is_some() {
                return Err("extra waveform column".into());
            }
        }
        Self::new(time, channels)
    }
    pub fn signal(&self, name: &str) -> Result<Signal<'_>> {
        let channel = self
            .channels
            .iter()
            .find(|c| c.name == name)
            .ok_or("unknown channel")?;
        Ok(Signal {
            time: &self.time,
            channel,
        })
    }
    pub fn compare(&self, reference: &Self, tol: Tolerance) -> Result<Vec<(&str, Metrics)>> {
        if self.time != reference.time || self.channels.len() != reference.channels.len() {
            return Err("time axis or channel count differs".into());
        }
        self.channels
            .iter()
            .map(|c| {
                let r = reference.signal(&c.name)?;
                if c.unit != r.unit() {
                    return Err(format!("unit differs for {}", c.name));
                }
                Ok((c.name.as_str(), tol.compare(&c.values, r.values())?))
            })
            .collect()
    }
}
