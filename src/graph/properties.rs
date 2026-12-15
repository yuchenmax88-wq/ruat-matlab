//! Source-preserving access to the existing literal scalar Gain grammar.
//! The graph parser collects spans from its own tokens; no second lexer.
use super::{Description, Graph, Result, number, source_column};
use std::ops::Range;

const LITERAL_LIMIT: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GainParameter {
    pub id: String,
    pub literal: String,
    pub unit: String,
    pub output: String,
    /// Explicit input spelling, or the output spelling for implicit unit gain.
    /// A dimension inferred by the compiler is not reported as a source unit.
    pub input: Option<String>,
    pub span: Range<usize>,
    pub line: usize,
    pub column: usize,
}

impl GainParameter {
    pub(super) fn located(
        text: &str,
        raw_line: &str,
        line: usize,
        desc: &Description,
        args: &[&str],
    ) -> Result<Self> {
        let Some((&value, tail)) = args.split_first() else {
            return Err("G_PROPERTY gain has no literal argument".into());
        };
        let start = (value.as_ptr() as usize)
            .checked_sub(text.as_ptr() as usize)
            .ok_or("G_PROPERTY invalid source start")?;
        let end = start
            .checked_add(value.len())
            .ok_or("G_PROPERTY invalid source end")?;
        if text.get(start..end) != Some(value) {
            return Err("G_PROPERTY literal source position is not verified".into());
        }
        Ok(Self {
            id: desc.id.clone(),
            literal: value.into(),
            unit: tail.first().copied().unwrap_or("1").into(),
            output: desc.unit.clone(),
            input: match tail {
                [] => Some(desc.unit.clone()),
                [_, input] => Some((*input).into()),
                _ => None,
            },
            span: start..end,
            line,
            column: source_column(raw_line, value),
        })
    }

    pub fn editable(&self) -> bool {
        validate_literal(&self.literal).is_ok()
    }
}

#[derive(Debug)]
pub struct GainPatch {
    pub target: GainParameter,
    pub replacement: String,
    /// Candidate only: validate it in the caller's actual project context.
    pub source: String,
}

fn validate_literal(token: &str) -> Result<()> {
    if token.is_empty()
        || token.len() > LITERAL_LIMIT
        || !token
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return Err(
            "G_PROPERTY expected one finite decimal literal (up to 64 ASCII characters)".into(),
        );
    }
    let value = number(token)?;
    // A literal that silently becomes zero is not a faithful editor commit.
    if value == 0.
        && token
            .split(['e', 'E'])
            .next()
            .is_some_and(|mantissa| mantissa.bytes().any(|b| matches!(b, b'1'..=b'9')))
    {
        return Err("G_PROPERTY gain is too small to represent without underflow".into());
    }
    Ok(())
}

impl Graph {
    /// Return properties only from a successfully compiled graph. Source
    /// positions refer to original UTF-8 bytes, despite BOM/CRLF and comments.
    pub fn gain_parameters(text: &str) -> Result<Vec<GainParameter>> {
        let mut gains = Vec::new();
        Self::parse_source_impl(text, Some(&mut gains)).map_err(|issue| issue.detail)?;
        Ok(gains)
    }

    /// Build a candidate that differs from its verified source by one literal
    /// only. This does not compile, run, or save the new project on its own.
    pub fn propose_gain_patch(
        text: &str,
        id: &str,
        expected: &str,
        replacement: &str,
    ) -> Result<GainPatch> {
        validate_literal(replacement)?;
        let gains = Self::gain_parameters(text)?;
        let mut matching = gains.into_iter().filter(|value| value.id == id);
        let target = matching
            .next()
            .ok_or("G_PROPERTY not a supported Gain block")?;
        if matching.next().is_some()
            || !target.editable()
            || target.literal != expected
            || text.get(target.span.clone()) != Some(expected)
        {
            return Err("G_PROPERTY stale, ambiguous, or unsupported Gain literal".into());
        }
        let mut source = text.to_owned();
        source.replace_range(target.span.clone(), replacement);
        Ok(GainPatch {
            target,
            replacement: replacement.into(),
            source,
        })
    }
}
