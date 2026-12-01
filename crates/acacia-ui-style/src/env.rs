//! Environment values: what the surface tells a declaration about itself.
//!
//! `env(safe-area-inset-top)` and its three siblings are how far in from each
//! edge of the surface a document is free to be read: the strip a notch, a
//! rounded corner or a system bar covers. They are not units and not custom
//! properties. They are functions the surface answers, and like `var()` they
//! are answered on the token stream before any grammar reads it, so every
//! place a length may be written takes them without knowing they exist.
//!
//! A name this runtime does not report is answered by the fallback the author
//! wrote for it, which is what makes a stylesheet that asks for tomorrow's
//! environment value readable today. One written without a fallback is refused
//! and reported, rather than left in the stream for a grammar to trip over.

use std::borrow::Cow;
use std::ops::Range;

use cssparser::{ParseError, Parser, Token};

use crate::units::{SafeArea, Side};

/// Why a token stream's environment values could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvError {
    /// An `env()` names a value this runtime does not report, and gives no
    /// fallback to use instead.
    Unknown(String),
    /// An `env()` is neither `env(<name>)` nor `env(<name>, <fallback>)`.
    Malformed,
}

/// Whether `css` reads any environment value.
///
/// This is what a declaration is checked with where it is written: a value
/// that asks the surface a question cannot be read there.
pub(crate) fn uses(css: &str) -> Result<bool, EnvError> {
    Ok(!scan(css)?.is_empty())
}

/// `css` with every environment value replaced by what the surface answers,
/// and whether an answer came from `safe_area` rather than from a fallback.
///
/// The second half is what says the value depends on the surface: a stream
/// that only took fallbacks reads nothing the surface can change.
/// Which surface facts an `env()` substitution read.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct EnvReads {
    pub safe_area: bool,
    pub keyboard_inset: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EnvTarget {
    SafeArea(Side),
    KeyboardInsetBottom,
}

impl EnvTarget {
    fn named(name: &str) -> Option<Self> {
        if let Some(side) = Side::inset_named(name) {
            return Some(Self::SafeArea(side));
        }
        (name == "keyboard-inset-bottom").then_some(Self::KeyboardInsetBottom)
    }
}

pub(crate) fn substitute(
    css: &str,
    safe_area: SafeArea,
    keyboard_inset_bottom: f32,
) -> Result<(Cow<'_, str>, EnvReads), EnvError> {
    let found = scan(css)?;
    if found.is_empty() {
        return Ok((Cow::Borrowed(css), EnvReads::default()));
    }
    let mut reads = EnvReads::default();
    let mut substituted = String::with_capacity(css.len());
    let mut written = 0;
    for value in found {
        let answer = match value.target {
            Some(EnvTarget::SafeArea(side)) => {
                reads.safe_area = true;
                let inset = safe_area.inset(side);
                Cow::Owned(format!("{inset}px"))
            }
            Some(EnvTarget::KeyboardInsetBottom) => {
                reads.keyboard_inset = true;
                let inset = keyboard_inset_bottom.max(0.0);
                Cow::Owned(format!("{inset}px"))
            }
            None => match &value.fallback {
                Some(fallback) => {
                    let (text, nested) = substitute(fallback, safe_area, keyboard_inset_bottom)?;
                    reads.safe_area |= nested.safe_area;
                    reads.keyboard_inset |= nested.keyboard_inset;
                    Cow::Owned(text.into_owned())
                }
                None => return Err(EnvError::Unknown(value.name)),
            },
        };
        substituted.push_str(&css[written..value.span.start]);
        substituted.push_str(&answer);
        written = value.span.end;
    }
    substituted.push_str(&css[written..]);
    Ok((Cow::Owned(substituted), reads))
}

/// One `env()` written in a token stream.
struct EnvValue {
    /// The bytes the whole `env(...)` occupies.
    span: Range<usize>,
    /// The environment value it names, lowercased.
    name: String,
    /// The surface fact that name asks about, or `None` when unsupported.
    target: Option<EnvTarget>,
    /// What it falls back to when the name is not reported.
    fallback: Option<String>,
}

/// Every `env()` written in `css`, at any depth, in source order. One inside
/// another's fallback is not listed: answering the outer one replaces the
/// fallback with what it says.
fn scan(css: &str) -> Result<Vec<EnvValue>, EnvError> {
    let mut parser = Parser::new(css);
    let mut found = Vec::new();
    scan_block(&mut parser, &mut found)?;
    Ok(found)
}

fn scan_block(input: &mut Parser<'_>, found: &mut Vec<EnvValue>) -> Result<(), EnvError> {
    loop {
        let start = input.position().byte_index();
        let Ok(token) = input.next_including_whitespace_and_comments().cloned() else {
            return Ok(());
        };
        match token {
            Token::Function(ref name) if name.eq_ignore_ascii_case("env") => {
                let read = input
                    .parse_nested_block(|arguments| -> Result<_, ParseError<()>> { Ok(read_env(arguments)) })
                    .unwrap_or(Err(EnvError::Malformed))?;
                found.push(EnvValue {
                    span: start..input.position().byte_index(),
                    target: EnvTarget::named(&read.0),
                    name: read.0,
                    fallback: read.1,
                });
            }
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                input
                    .parse_nested_block(|nested| -> Result<_, ParseError<()>> { Ok(scan_block(nested, found)) })
                    .unwrap_or(Ok(()))?;
            }
            _ => {}
        }
    }
}

/// Read the arguments of one `env()`: the value it names, and the fallback it
/// gives for when nothing is reported under that name.
fn read_env(arguments: &mut Parser<'_>) -> Result<(String, Option<String>), EnvError> {
    let Ok(name) = arguments.expect_ident().map(|name| name.to_ascii_lowercase()) else {
        return Err(EnvError::Malformed);
    };
    if arguments.try_parse(|arguments| arguments.expect_comma()).is_err() {
        return if arguments.is_exhausted() {
            Ok((name, None))
        } else {
            Err(EnvError::Malformed)
        };
    }
    let start = arguments.position();
    while arguments.next_including_whitespace_and_comments().is_ok() {}
    // The space after the comma belongs to the function's own syntax, not to
    // the fallback, so what is written in the stream is what the author wrote
    // for the value and nothing else.
    let fallback = arguments.slice_from(start).trim().to_owned();
    Ok((name, Some(fallback)))
}

#[cfg(test)]
#[path = "tests/env/mod.rs"]
mod tests;
