//! Units whose length is decided by the element a declaration wins on.
//!
//! A length written in `px` says the same thing wherever it is written. `em`
//! and `rem` do not: they are multiples of the element's own computed font
//! size and of the document root's, so a value that uses one has no reading
//! until the cascade knows which element took it.
//!
//! They are resolved on the token stream, before any grammar reads it: the
//! unit becomes the pixel length it stands for on that element. Every place a
//! length may be written takes these units without knowing they exist,
//! `calc()` included, because by the time the grammar runs there is nothing
//! left but pixels.

use std::borrow::Cow;
use std::ops::Range;

use cssparser::{ParseError, Parser, ParserInput, Token};

/// The font size an element has before any declaration sets one.
pub const INITIAL_FONT_SIZE: f32 = 16.0;

/// What the element-dependent units are worth on one element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Context {
    /// The element's own computed font size, which `em` is a multiple of.
    pub font_size: f32,
    /// The document root's computed font size, which `rem` is a multiple of.
    pub root_font_size: f32,
}

impl Default for Context {
    /// The context of an element whose font size, and the root's, are still
    /// the initial one.
    fn default() -> Self {
        Self {
            font_size: INITIAL_FONT_SIZE,
            root_font_size: INITIAL_FONT_SIZE,
        }
    }
}

/// The element-dependent units a token stream uses.
///
/// A computed value records what it was resolved against, so a change to that
/// restyles the elements whose values used it and leaves the rest alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dependencies {
    font: bool,
    root_font: bool,
}

impl Dependencies {
    /// Whether the value depends on the element at all.
    pub fn any(self) -> bool {
        self.font || self.root_font
    }

    /// Whether it used `em`, which the element's own font size decides.
    pub fn font(self) -> bool {
        self.font
    }

    /// Whether it used `rem`, which the root element's font size decides.
    pub fn root_font(self) -> bool {
        self.root_font
    }

    /// Everything either side depends on.
    pub fn union(self, other: Self) -> Self {
        Self {
            font: self.font || other.font,
            root_font: self.root_font || other.root_font,
        }
    }

    fn with(self, unit: Unit) -> Self {
        match unit {
            Unit::Em => Self { font: true, ..self },
            Unit::Rem => Self {
                root_font: true,
                ..self
            },
        }
    }
}

/// A unit the element decides the length of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    /// The element's own computed font size.
    Em,
    /// The root element's computed font size.
    Rem,
}

impl Unit {
    /// The unit `written` names, when it is one of these. Unit identifiers are
    /// ASCII case-insensitive.
    fn named(written: &str) -> Option<Self> {
        if written.eq_ignore_ascii_case("em") {
            Some(Self::Em)
        } else if written.eq_ignore_ascii_case("rem") {
            Some(Self::Rem)
        } else {
            None
        }
    }

    /// What `value` of this unit is worth in pixels on an element.
    fn pixels(self, value: f32, context: &Context) -> f32 {
        match self {
            Self::Em => value * context.font_size,
            Self::Rem => value * context.root_font_size,
        }
    }
}

/// Why a token stream could not be resolved against an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitError {
    /// A length worked out to something that is not a finite pixel count.
    NotFinite,
}

/// The element-dependent units `css` uses, at any depth.
///
/// This is what a declaration is checked with where it is written: a value
/// that depends on the element cannot be read there.
pub(crate) fn dependencies(css: &str) -> Dependencies {
    lengths(css)
        .into_iter()
        .fold(Dependencies::default(), |found, length| {
            found.with(length.unit)
        })
}

/// `css` with every element-dependent unit rewritten as the pixel length it
/// stands for in `context`, and what that reading depended on.
pub(crate) fn resolve<'a>(
    css: &'a str,
    context: &Context,
) -> Result<(Cow<'a, str>, Dependencies), UnitError> {
    let found = lengths(css);
    if found.is_empty() {
        return Ok((Cow::Borrowed(css), Dependencies::default()));
    }
    let mut dependencies = Dependencies::default();
    let mut resolved = String::with_capacity(css.len());
    let mut written = 0;
    for length in found {
        let pixels = length.unit.pixels(length.value, context);
        if !pixels.is_finite() {
            return Err(UnitError::NotFinite);
        }
        dependencies = dependencies.with(length.unit);
        resolved.push_str(&css[written..length.span.start]);
        // A float writes itself as the shortest text that reads back as the
        // same number, so the rewritten stream says exactly what was measured.
        resolved.push_str(&pixels.to_string());
        resolved.push_str("px");
        written = length.span.end;
    }
    resolved.push_str(&css[written..]);
    Ok((Cow::Owned(resolved), dependencies))
}

/// One element-dependent length written in a token stream.
struct Length {
    /// The bytes the dimension token occupies.
    span: Range<usize>,
    /// The number written in front of the unit.
    value: f32,
    /// The unit it was written in.
    unit: Unit,
}

/// Every element-dependent length in `css`, at any depth, in source order.
fn lengths(css: &str) -> Vec<Length> {
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    let mut found = Vec::new();
    scan_block(&mut parser, &mut found);
    found
}

fn scan_block(input: &mut Parser<'_, '_>, found: &mut Vec<Length>) {
    loop {
        let start = input.position().byte_index();
        let Ok(token) = input.next_including_whitespace_and_comments().cloned() else {
            return;
        };
        match token {
            Token::Dimension {
                value, ref unit, ..
            } => {
                if let Some(unit) = Unit::named(unit) {
                    found.push(Length {
                        span: start..input.position().byte_index(),
                        value,
                        unit,
                    });
                }
            }
            Token::Function(_)
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::CurlyBracketBlock => {
                let _ = input.parse_nested_block(|nested| -> Result<(), ParseError<'_, ()>> {
                    scan_block(nested, found);
                    Ok(())
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "tests/units/mod.rs"]
mod tests;
