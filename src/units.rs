//! Canonical SI exponents in the order kg, m, s, A, K, mol, cd.
//! Scale and affine offsets are applied at I/O, never in expression arithmetic.
use crate::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dimension([i16; 7]);
pub const ONE: Dimension = Dimension([0; 7]);
pub const SECOND: Dimension = Dimension([0, 0, 1, 0, 0, 0, 0]);

impl Dimension {
    pub fn exponents(self) -> [i16; 7] {
        self.0
    }
    pub fn combine(self, rhs: Self, op: u8) -> Result<Self> {
        match op {
            b'+' | b'-' if self == rhs => Ok(self),
            b'+' | b'-' => Err("addition/subtraction requires matching units".into()),
            b'*' => self.add_multiple(rhs, 1),
            b'/' => self.add_multiple(rhs, -1),
            _ => Err("unknown operator".into()),
        }
    }
    fn add_multiple(self, other: Self, n: i16) -> Result<Self> {
        let dims = std::array::from_fn(|i| self.0[i] + n * other.0[i]);
        if dims.iter().any(|d| d.abs() > 64) {
            return Err("unit exponent exceeds limit".into());
        }
        Ok(Self(dims))
    }
}

/// Named quantities add semantic checks beyond the seven SI exponents.
/// General products/quotients remain dimension-only unless named below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ordinary,
    AbsoluteTemperature,
    Angle,
    AngularSpeed,
    Frequency,
    Boolean,
}
#[derive(Clone, Copy, Debug)]
pub struct Unit {
    pub kind: Kind,
    pub dimension: Dimension,
    scale: f64,
    offset: f64,
    kelvin: bool,
    ambiguous_signal: bool,
}

#[derive(Clone, Copy)]
enum AtomKind {
    Unity,
    Angle,
    Time,
    Frequency,
    Kelvin,
    Other,
}

impl AtomKind {
    fn of_base(name: &str) -> Self {
        match name {
            "1" => Self::Unity,
            "rad" | "deg" => Self::Angle,
            "s" => Self::Time,
            "Hz" => Self::Frequency,
            "K" => Self::Kelvin,
            _ => Self::Other,
        }
    }
}

fn base(name: &str) -> Option<[i16; 7]> {
    Some(match name {
        "1" | "rad" | "sr" => [0; 7],
        "kg" | "g" => [1, 0, 0, 0, 0, 0, 0],
        "m" => [0, 1, 0, 0, 0, 0, 0],
        "s" => SECOND.0,
        "A" => [0, 0, 0, 1, 0, 0, 0],
        "K" => [0, 0, 0, 0, 1, 0, 0],
        "mol" => [0, 0, 0, 0, 0, 1, 0],
        "cd" => [0, 0, 0, 0, 0, 0, 1],
        "Hz" => [0, 0, -1, 0, 0, 0, 0],
        "N" => [1, 1, -2, 0, 0, 0, 0],
        "Pa" => [1, -1, -2, 0, 0, 0, 0],
        "J" => [1, 2, -2, 0, 0, 0, 0],
        "W" => [1, 2, -3, 0, 0, 0, 0],
        "C" => [0, 0, 1, 1, 0, 0, 0],
        "V" => [1, 2, -3, -1, 0, 0, 0],
        "ohm" | "Ohm" | "Ω" => [1, 2, -3, -2, 0, 0, 0],
        "S" => [-1, -2, 3, 2, 0, 0, 0],
        "F" => [-1, -2, 4, 2, 0, 0, 0],
        "H" => [1, 2, -2, -2, 0, 0, 0],
        "Wb" => [1, 2, -2, -1, 0, 0, 0],
        "T" => [1, 0, -2, -1, 0, 0, 0],
        "L" => [0, 3, 0, 0, 0, 0, 0],
        _ => return None,
    })
}
fn atom(name: &str) -> Result<(Dimension, f64, AtomKind)> {
    let factor = |s: &str| if matches!(s, "g" | "L") { 1e-3 } else { 1. };
    if let Some(d) = base(name) {
        return Ok((Dimension(d), factor(name), AtomKind::of_base(name)));
    }
    if name == "deg" {
        return Ok((ONE, std::f64::consts::PI / 180., AtomKind::Angle));
    }
    for (prefix, scale) in [
        ("T", 1e12),
        ("G", 1e9),
        ("M", 1e6),
        ("k", 1e3),
        ("h", 1e2),
        ("da", 1e1),
        ("d", 1e-1),
        ("c", 1e-2),
        ("m", 1e-3),
        ("u", 1e-6),
        ("µ", 1e-6),
        ("μ", 1e-6),
        ("n", 1e-9),
        ("p", 1e-12),
        ("f", 1e-15),
    ] {
        if let Some(s) = name.strip_prefix(prefix)
            && !matches!(s, "kg" | "1")
            && let Some(d) = base(s)
        {
            return Ok((Dimension(d), scale * factor(s), AtomKind::of_base(s)));
        }
    }
    Err(format!("unknown unit {name}"))
}

impl Unit {
    /// Flat products/quotients with signed integer powers, evaluated left to right.
    pub fn parse(s: &str) -> Result<Self> {
        if s.is_empty() || s.len() > 96 {
            return Err("empty or oversized unit".into());
        }
        if matches!(s, "degC" | "°C" | "degF" | "°F") {
            let (scale, offset) = if s.ends_with('C') {
                (1., 273.15)
            } else {
                (5. / 9., 459.67 * 5. / 9.)
            };
            return Ok(Self {
                kind: Kind::AbsoluteTemperature,
                dimension: Dimension([0, 0, 0, 0, 1, 0, 0]),
                scale,
                offset,
                kelvin: false,
                ambiguous_signal: false,
            });
        }
        let mut dimension = ONE;
        let mut scale = 1.;
        let mut sign = 1i16;
        let (mut angle, mut time, mut frequency, mut kelvin) = (0i32, 0i32, 0i32, 0i32);
        let mut other = false;
        for part in s.split_inclusive(['*', '/']) {
            let item = part.trim_end_matches(['*', '/']);
            let (name, power) = if let Some((name, exp)) = item.split_once('^') {
                let n = exp.parse::<i16>().map_err(|_| "invalid unit power")?;
                if !(-64..=64).contains(&n) {
                    return Err("unit exponent exceeds limit".into());
                }
                (name, n * sign)
            } else {
                (item, sign)
            };
            let (d, f, primitive) = atom(name)?;
            let exponent = i32::from(power);
            match primitive {
                AtomKind::Unity => (),
                AtomKind::Angle => angle += exponent,
                AtomKind::Time => time += exponent,
                AtomKind::Frequency => frequency += exponent,
                AtomKind::Kelvin => kelvin += exponent,
                AtomKind::Other => other |= exponent != 0,
            }
            dimension = dimension.add_multiple(d, power)?;
            scale *= f.powi(power as i32);
            if !scale.is_normal() {
                return Err("unit scale out of range".into());
            }
            sign = if part.ends_with('/') { -1 } else { 1 };
        }
        if s.ends_with(['*', '/']) {
            return Err("trailing unit operator".into());
        }
        // Classify named quantities from their parsed factors. Bare reciprocal
        // seconds remain an ordinary rate; they do not specify cycles or radians.
        let kind = match (angle, time, frequency, kelvin, other) {
            (1, 0, 0, 0, false) => Kind::Angle,
            (1, -1, 0, 0, false) => Kind::AngularSpeed,
            (0, 0, 1, 0, false) => Kind::Frequency,
            _ => Kind::Ordinary,
        };
        Ok(Self {
            kind,
            dimension,
            scale,
            offset: 0.,
            kelvin: (angle, time, frequency, kelvin, other) == (0, 0, 0, 1, false),
            ambiguous_signal: kind == Kind::Ordinary && (angle != 0 || frequency != 0),
        })
    }

    /// Old project/database formats have no distinction between temperature
    /// scales and temperature intervals. Only those parameter APIs use this
    /// grouping, never graph ports (where K is linear).
    pub(crate) fn legacy_parameter_kind(self) -> Kind {
        if self.kelvin {
            Kind::AbsoluteTemperature
        } else {
            self.kind
        }
    }
    pub(crate) fn coherent(s: &str) -> Result<Dimension> {
        let u = Self::parse(s)?;
        if u.scale != 1. || u.offset != 0. {
            return Err(format!("legacy catalog requires coherent SI units: {s}"));
        }
        Ok(u.dimension)
    }
    /// Returns the scale for differences; offsets are never multiplied by gains.
    pub fn scale(self) -> f64 {
        self.scale
    }
    pub fn affine(self) -> bool {
        self.offset != 0.
    }
    pub fn to_si(self, x: f64) -> Result<f64> {
        let y = x * self.scale + self.offset;
        if !y.is_finite() || (x != 0. && y == 0. && self.offset == 0.) {
            return Err("unit conversion out of range".into());
        }
        Ok(y)
    }
    pub fn from_si(self, x: f64) -> Result<f64> {
        let y = (x - self.offset) / self.scale;
        if !y.is_finite() || (x != self.offset && y == 0.) {
            return Err("unit conversion out of range".into());
        }
        Ok(y)
    }
    pub fn convert(self, x: f64, to: Self) -> Result<f64> {
        if self.dimension != to.dimension {
            return Err("incompatible units".into());
        }
        if (self.ambiguous_signal && to.kind != Kind::Ordinary)
            || (to.ambiguous_signal && self.kind != Kind::Ordinary)
        {
            return Err(
                "ambiguous angle or frequency units; use an explicit equivalent unit".into(),
            );
        }
        // The factor 2π is appropriate only for the explicitly named pair.
        // A decay constant 1/s is not necessarily a cycle frequency.
        // Form the per-revolution factor first (exactly 360 in degrees).
        let per_turn = |u: Self| std::f64::consts::TAU / u.scale;
        let z = match (self.kind, to.kind) {
            (Kind::Frequency, Kind::AngularSpeed) => x * (self.scale * per_turn(to)),
            (Kind::AngularSpeed, Kind::Frequency) => x / (to.scale * per_turn(self)),
            _ => return to.from_si(self.to_si(x)?),
        };
        if !z.is_finite() || (z == 0. && x != 0.) {
            return Err("unit conversion out of range".into());
        }
        Ok(z)
    }
}

pub(crate) fn validate_value(symbol: &str, value: f64) -> Result<()> {
    let unit = Unit::parse(symbol)?;
    let x = unit.to_si(value)?;
    // Legacy parameter tables have no constraints column. Keep their passive
    // component convention only for simple named units, not e.g. signed rad/s.
    // Signal values are not parameter fields and never go through this policy.
    if x <= 0.
        && (unit.kind == Kind::Frequency
            || (!symbol.contains(['*', '/', '^'])
                && ["ohm", "F", "H", "s"]
                    .iter()
                    .any(|s| base(s) == Some(unit.dimension.0))))
    {
        return Err(format!("{symbol} must be positive"));
    }
    Ok(())
}
