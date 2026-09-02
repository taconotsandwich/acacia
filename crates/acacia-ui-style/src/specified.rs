//! Specified values: what a declaration says, kept until the cascade knows
//! which declaration wins.
//!
//! A declaration is the longhand it sets, the component values the author
//! wrote for it, and where they were written. The typed value is a reading of
//! those component values, and the reading happens as late as it has to: the
//! style parser reads authored CSS once, because nothing about an element can
//! change what a stylesheet says, while a value that only exists at runtime is
//! read when it wins its longhand and is never read at all when something with
//! more weight beats it.
//!
//! Keeping the component values is what makes a refused value reportable. A
//! declaration the cascade cannot read names the longhand it was setting, the
//! text that was written, and the place it was written, instead of vanishing.

use std::borrow::Cow;
use std::fmt;

use acacia_ui_api::UiPropertyId;
use serde::{Deserialize, Serialize};

use crate::parser::{parse_property_value, split_important, CssLocation};
use crate::property::registry;
use crate::property::CssProperty;

/// Where a specified value was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpecifiedOrigin {
    /// Authored CSS, at this position in the source it was parsed from.
    Authored(CssLocation),
    /// A style override written at runtime through the presentation surface.
    Presentation,
}

impl fmt::Display for SpecifiedOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SpecifiedOrigin::Authored(location) => {
                write!(f, "line {}, column {}", location.line, location.column)
            }
            SpecifiedOrigin::Presentation => write!(f, "a runtime style override"),
        }
    }
}

/// One declaration: the value it gives its longhand, and its weight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Declaration {
    /// The value this declaration gives its longhand.
    pub value: SpecifiedValue,
    /// Whether the author marked it `!important`.
    pub important: bool,
}

impl Declaration {
    /// The longhand this declaration sets.
    pub fn property(&self) -> UiPropertyId {
        self.value.property()
    }

    /// The typed value this declaration was read as before the cascade ran, or
    /// `None` when reading it waits until the declaration wins.
    pub fn parsed(&self) -> Option<&CssProperty> {
        self.value.parsed()
    }
}

/// One declaration's value, as the author wrote it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpecifiedValue {
    /// The longhand this value sets.
    property: UiPropertyId,
    /// The shorthand the value was written under, when it was not written
    /// under this longhand's own name.
    shorthand: Option<String>,
    /// The component values, verbatim and without `!important`.
    css: String,
    /// Where they were written.
    origin: SpecifiedOrigin,
    /// How the cascade gets the typed value.
    reading: Reading,
}

/// How the cascade gets a specified value's typed value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Reading {
    /// The grammar read the component values where they were written, because
    /// nothing about the element they apply to can change what they mean.
    Parsed(CssProperty),
    /// The component values are read when this declaration wins its longhand,
    /// and not before.
    Deferred,
}

impl SpecifiedValue {
    /// A value the style parser read while parsing authored CSS.
    pub(crate) fn authored(
        css: &str,
        location: CssLocation,
        shorthand: Option<&str>,
        parsed: CssProperty,
    ) -> Self {
        Self {
            property: parsed.id(),
            shorthand: shorthand.map(str::to_owned),
            css: css.trim().to_owned(),
            origin: SpecifiedOrigin::Authored(location),
            reading: Reading::Parsed(parsed),
        }
    }

    /// A value a runtime style override gives `property`, read only if it wins.
    fn presentation(property: UiPropertyId, shorthand: Option<&str>, css: &str) -> Self {
        Self {
            property,
            shorthand: shorthand.map(str::to_owned),
            css: css.trim().to_owned(),
            origin: SpecifiedOrigin::Presentation,
            reading: Reading::Deferred,
        }
    }

    /// The longhand this value sets.
    pub fn property(&self) -> UiPropertyId {
        self.property
    }

    /// The component values, as written.
    pub fn css(&self) -> &str {
        &self.css
    }

    /// Where the component values were written.
    pub fn origin(&self) -> SpecifiedOrigin {
        self.origin
    }

    /// The property name the component values were written under: the
    /// shorthand that writes this longhand, or the longhand's own name.
    pub fn written_as(&self) -> &str {
        match &self.shorthand {
            Some(shorthand) => shorthand,
            None => registry::longhand_css_name(self.property)
                .expect("a specified value sets a canonical longhand"),
        }
    }

    /// The typed value this value was read as before the cascade ran, or
    /// `None` when reading it waits until the declaration wins.
    pub fn parsed(&self) -> Option<&CssProperty> {
        match &self.reading {
            Reading::Parsed(parsed) => Some(parsed),
            Reading::Deferred => None,
        }
    }

    /// The typed value this declaration gives its longhand.
    ///
    /// A value already read where it was written costs nothing here. A
    /// deferred value is read now, with the grammar of the name it was written
    /// under, and a grammar that refuses it says so.
    pub fn compute(&self) -> Result<Cow<'_, CssProperty>, StyleDiagnostic> {
        match &self.reading {
            Reading::Parsed(parsed) => Ok(Cow::Borrowed(parsed)),
            Reading::Deferred => self.read().map(Cow::Owned).ok_or_else(|| self.refused()),
        }
    }

    /// Read the component values with the grammar of the name they were
    /// written under, and take the part that sets this longhand.
    fn read(&self) -> Option<CssProperty> {
        parse_property_value(self.written_as(), &self.css)
            .ok()?
            .into_iter()
            .find(|property| property.id() == self.property)
    }

    /// This value, as the diagnostic that says the cascade refused it.
    fn refused(&self) -> StyleDiagnostic {
        StyleDiagnostic {
            property: self.property,
            written_as: self.written_as().to_owned(),
            value: self.css.clone(),
            origin: self.origin,
        }
    }
}

/// The declarations a runtime style override writes.
///
/// The value is not read here. A runtime override is a specified value like
/// any other: it is read when it wins its longhand, so an override something
/// weightier beats costs nothing, and one the grammar refuses is reported by
/// the cascade rather than dropped in silence. A shorthand writes one
/// declaration per longhand it sets, each carrying the whole shorthand value,
/// because which part of it a longhand takes is only known once it is read.
///
/// A name that is neither a canonical longhand nor a shorthand writes nothing.
pub fn presentation_declarations(name: &str, value: &str) -> Vec<Declaration> {
    let (css, important) = split_important(value);
    let targets: Vec<(UiPropertyId, Option<&str>)> = match registry::longhand_id(name) {
        Some(property) => vec![(property, None)],
        None => registry::shorthand_longhands(name)
            .into_iter()
            .map(|property| (property, Some(name)))
            .collect(),
    };
    targets
        .into_iter()
        .map(|(property, shorthand)| Declaration {
            value: SpecifiedValue::presentation(property, shorthand, css),
            important,
        })
        .collect()
}

/// The declaration a runtime surface writes for a value it already holds in
/// typed form.
///
/// A projection that works out its own geometry has the value, not the text
/// that would spell it, so the value is kept as it is and read straight back
/// rather than printed and parsed again. Nothing was written for it, so its
/// component values are empty; what it sets is the longhand the value names.
pub fn presentation_declaration(property: CssProperty) -> Declaration {
    Declaration {
        value: SpecifiedValue {
            property: property.id(),
            shorthand: None,
            css: String::new(),
            origin: SpecifiedOrigin::Presentation,
            reading: Reading::Parsed(property),
        },
        important: false,
    }
}

/// A winning declaration whose value the cascade could not read.
///
/// The declaration is dropped exactly as a value the parser refuses is
/// dropped, so the longhand keeps the value it inherited or its initial one.
/// The diagnostic says which longhand lost its value, what was written for it,
/// and where, so nothing is refused in silence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleDiagnostic {
    /// The longhand whose winning declaration was refused.
    pub property: UiPropertyId,
    /// The property name the refused value was written under.
    pub written_as: String,
    /// The component values that were refused.
    pub value: String,
    /// Where they were written.
    pub origin: SpecifiedOrigin,
}

impl fmt::Display for StyleDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unsupported value for `{}`: `{}`",
            self.written_as, self.value
        )?;
        if let Some(name) = registry::longhand_css_name(self.property) {
            if name != self.written_as {
                write!(f, " (sets `{name}`)")?;
            }
        }
        write!(f, ", written at {}", self.origin)
    }
}

#[cfg(test)]
#[path = "tests/specified/mod.rs"]
mod tests;
