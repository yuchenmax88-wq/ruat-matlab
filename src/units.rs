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
fn atom(name: &str) -> Result<(Dimension, f64)> {
    let factor = |s: &str| if matches!(s, "g" | "L") { 1e-3 } else { 1. };
    if let Some(d) = base(name) {
        return Ok((Dimension(d), factor(name)));
    }
    if name == "deg" {
        return Ok((ONE, std::f64::consts::PI / 180.));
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
            return Ok((Dimension(d), scale * factor(s)));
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
            });
        }
        let mut dimension = ONE;
        let mut scale = 1.;
        let mut sign = 1i16;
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
            let (d, f) = atom(name)?;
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
        let simple = |name: &str| !name.contains(['*', '/', '^']);
        let angle = |name: &str| name == "deg" || (simple(name) && name.ends_with("rad"));
        let kind = if angle(s) {
            Kind::Angle
        } else if s.strip_suffix("/s").is_some_and(angle) {
            Kind::AngularSpeed
        } else if simple(s) && s.ends_with("Hz") {
            Kind::Frequency
        } else {
            Kind::Ordinary
        };
        Ok(Self {
            kind,
            dimension,
            scale,
            offset: 0.,
        })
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
        && !symbol.contains(['*', '/', '^'])
        && ["ohm", "F", "H", "s", "Hz"]
            .iter()
            .any(|s| base(s) == Some(unit.dimension.0))
    {
        return Err(format!("{symbol} must be positive"));
    }
    Ok(())
}
