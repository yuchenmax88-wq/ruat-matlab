//! A science-first project without implicit files or model creation.
//!
//! The version-1 outer envelope holds exactly one typed science capture and
//! optionally one complete legacy workbench archive. The latter is borrowed
//! as exact UTF-8 bytes, not reconstructed by the legacy encoder. A capture
//! and a model in the same envelope are independent: a science replay is not
//! a circuit run, and is not the model's independent reference evidence.
//! This module does not interpret labels or model comments as paths.
use super::{EngineeringProject, HEADER, MAX_BYTES};
use crate::{Result, data::ScienceCapture};

pub const SCIENCE_PROJECT_HEADER: &str = "ruat-science-project 1";
pub const MAX_SCIENCE_PROJECT_BYTES: usize = MAX_BYTES;
const SCIENCE: &str = "science ";
const ENGINEERING: &str = "engineering ";
const FRAME_LINE_LIMIT: usize = 64;

/// A validated project with one capture and optional exact engineering bytes.
///
/// The engineering view is borrowed from the input so a large legacy
/// attachment needn't be cloned merely to preserve it. No public mutator
/// changes or drops either part; callers may instantiate a checked model
/// separately with [Self::engineering].
pub struct ScienceProject<'a> {
    capture: ScienceCapture,
    engineering_text: Option<&'a str>,
}

impl<'a> ScienceProject<'a> {
    pub fn from_capture(capture: ScienceCapture, engineering: Option<&'a [u8]>) -> Result<Self> {
        let encoded = capture.encode();
        required_bytes(encoded.len(), engineering.map_or(0, <[u8]>::len))?;
        let engineering_text = engineering.map(validate_engineering).transpose()?;
        Ok(Self {
            capture,
            engineering_text,
        })
    }

    /// Decode the distinct outer envelope. A standalone old workbench archive
    /// is not implicitly upgraded or supplied with a missing science project.
    pub fn decode(mut raw: &'a [u8]) -> Result<Self> {
        let length = raw.len();
        if length > MAX_SCIENCE_PROJECT_BYTES {
            return Err("P_SCIENCE_PROJECT_LIMIT envelope exceeds 96 MiB".into());
        }
        if line(&mut raw)? != SCIENCE_PROJECT_HEADER {
            return Err("P_SCIENCE_PROJECT_VERSION expected ruat-science-project 1".into());
        }
        let scientific = size(&mut raw, SCIENCE)?;
        let engineering = size(&mut raw, ENGINEERING)?;
        let total = required_bytes(scientific, engineering)?;
        if !line(&mut raw)?.is_empty() || length != total || raw.len() != scientific + engineering {
            return Err("P_SCIENCE_PROJECT_FRAME wrong segment lengths or trailing bytes".into());
        }
        let (capture, embedded) = raw.split_at(scientific);
        let capture = ScienceCapture::decode(capture)?;
        let engineering_text = if engineering == 0 {
            None
        } else {
            Some(validate_engineering(embedded)?)
        };
        Ok(Self {
            capture,
            engineering_text,
        })
    }

    /// Produce canonical outer framing while preserving the embedded
    /// engineering archive verbatim, including asset order and formatting.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let capture = self.capture.encode();
        let engineering = self.engineering_bytes().unwrap_or_default();
        let size = required_bytes(capture.len(), engineering.len())?;
        let header = format!(
            "{SCIENCE_PROJECT_HEADER}\n{SCIENCE}{}\n{ENGINEERING}{}\n\n",
            capture.len(),
            engineering.len(),
        );
        let mut out = Vec::new();
        out.try_reserve_exact(size)
            .map_err(|_| "P_SCIENCE_PROJECT_LIMIT could not reserve envelope output")?;
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&capture);
        out.extend_from_slice(engineering);
        Ok(out)
    }

    pub fn capture(&self) -> &ScienceCapture {
        &self.capture
    }

    pub fn engineering_bytes(&self) -> Option<&'a [u8]> {
        self.engineering_text.map(str::as_bytes)
    }

    /// Compile the local, immutable legacy envelope independently of the
    /// science capture. Neither this call nor decoding runs the model.
    pub fn engineering(&self) -> Result<Option<EngineeringProject>> {
        self.engineering_text
            .map(EngineeringProject::open)
            .transpose()
    }
}

fn required_bytes(science_len: usize, engineering_len: usize) -> Result<usize> {
    if science_len == 0 {
        return Err("P_SCIENCE_PROJECT_FRAME science segment is required".into());
    }
    let digits = |count: usize| count.checked_ilog10().unwrap_or(0) as usize + 1;
    let overhead = SCIENCE_PROJECT_HEADER.len()
        + SCIENCE.len()
        + ENGINEERING.len()
        + digits(science_len)
        + digits(engineering_len)
        + 4;
    science_len
        .checked_add(engineering_len)
        .and_then(|bytes| bytes.checked_add(overhead))
        .filter(|&bytes| bytes <= MAX_SCIENCE_PROJECT_BYTES)
        .ok_or_else(|| "P_SCIENCE_PROJECT_LIMIT combined envelope exceeds 96 MiB".into())
}

fn validate_engineering(embedded: &[u8]) -> Result<&str> {
    let text = std::str::from_utf8(embedded)
        .map_err(|_| "P_SCIENCE_PROJECT_ENGINEERING embedded archive must be UTF-8")?;
    if !text
        .strip_prefix(HEADER)
        .is_some_and(|s| s.starts_with('\n'))
    {
        return Err(
            "P_SCIENCE_PROJECT_ENGINEERING expected exactly one ruat-workbench 1 archive".into(),
        );
    }
    EngineeringProject::open(text).map_err(|e| format!("P_SCIENCE_PROJECT_ENGINEERING {e}"))?;
    Ok(text)
}

fn line<'a>(rest: &mut &'a [u8]) -> Result<&'a str> {
    let delimiter = rest
        .iter()
        .take(FRAME_LINE_LIMIT)
        .position(|&b| b == b'\n')
        .ok_or("P_SCIENCE_PROJECT_FRAME missing or oversized header line")?;
    let text = std::str::from_utf8(&rest[..delimiter])
        .map_err(|_| "P_SCIENCE_PROJECT_FRAME header must be UTF-8")?;
    *rest = &rest[delimiter + 1..];
    Ok(text)
}

fn size(raw: &mut &[u8], key: &str) -> Result<usize> {
    let encoded = line(raw)?
        .strip_prefix(key)
        .ok_or_else(|| format!("P_SCIENCE_PROJECT_FRAME expected {key:?}"))?;
    if encoded.is_empty()
        || encoded.len() > 9
        || encoded.len() > 1 && encoded.starts_with('0')
        || !encoded.bytes().all(|b| b.is_ascii_digit())
    {
        // A valid archive, including the header, has at most nine decimal digits.
        // Reject oversized numerals before parsing their integer value.
        return Err(
            "P_SCIENCE_PROJECT_FRAME expected a canonical byte count with at most nine digits"
                .into(),
        );
    }
    encoded
        .parse::<usize>()
        .map_err(|_| "P_SCIENCE_PROJECT_FRAME invalid byte count".into())
}
