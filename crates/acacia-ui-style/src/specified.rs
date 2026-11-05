//! Specified values: what a declaration says, kept until the cascade knows
//! which declaration wins.
//!
//! A declaration is what it sets, the component values the author wrote for
//! it, and where they were written. The typed value is a reading of those
//! component values, and the reading happens as late as it has to: authored
//! CSS that names no custom property is read where it is written, because
//! nothing about an element can change what it says, while a value that only
//! exists at runtime or that reads a custom property is read when it wins its
//! longhand and is never read at all when something with more weight beats it.
//!
//! Keeping the component values is what makes a refused value reportable. A
//! declaration the cascade cannot read names what it was setting, the text
//! that was written, and the place it was written, instead of vanishing.

use std::borrow::Cow;
use std::fmt;

use acacia_ui_api::UiPropertyId;
use serde::{Deserialize, Serialize};

use crate::custom::{self, CustomProperties, SubstitutionError};
use crate::env::{self, EnvError};
use crate::parser::{CssLocation, PropertyError, parse_property_value, split_important};
use crate::property::CssProperty;
use crate::property::registry;
use crate::units;

/// What a declaration sets.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeclarationTarget {
    /// A canonical longhand, which has a grammar and a computed value.
    Longhand(UiPropertyId),
    /// A custom property, which has neither: it holds the token stream a
    /// `var()` puts into a declaration that does.
    Custom(String),
}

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

/// One declaration: the value it gives what it sets, and its weight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Declaration {
    /// The value this declaration gives.
    pub value: SpecifiedValue,
    /// Whether the author marked it `!important`.
    pub important: bool,
}

impl Declaration {
    /// What this declaration sets.
    pub fn target(&self) -> &DeclarationTarget {
        self.value.target()
    }

    /// The longhand this declaration sets, or `None` when it declares a custom
    /// property.
    pub fn longhand(&self) -> Option<UiPropertyId> {
        self.value.longhand()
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
    /// What this value sets.
    target: DeclarationTarget,
    /// The shorthand the value was written under, when it was not written
    /// under the name of what it sets.
    shorthand: Option<String>,
    /// The component values, verbatim and without `!important`.
    css: String,
    /// Where they were written.
    origin: SpecifiedOrigin,
    /// How the cascade gets the typed value.
    reading: Reading,
    /// The custom properties the component values read.
    references: Vec<String>,
}

/// How the cascade gets a specified value's typed value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Reading {
    /// The grammar read the component values where they were written, because
    /// nothing about the element they apply to can change what they mean.
    Parsed(CssProperty),
    /// The component values are read when this declaration wins, and not
    /// before.
    Deferred,
}

impl SpecifiedValue {
    /// A value the style parser read where it was written.
    fn read_here(
        css: &str,
        origin: SpecifiedOrigin,
        shorthand: Option<&str>,
        parsed: CssProperty,
    ) -> Self {
        Self {
            target: DeclarationTarget::Longhand(parsed.id()),
            shorthand: shorthand.map(str::to_owned),
            css: css.trim().to_owned(),
            origin,
            reading: Reading::Parsed(parsed),
            references: Vec::new(),
        }
    }

    /// A value whose reading waits until it wins, because what it means
    /// depends on the element it applies to.
    fn deferred(
        target: DeclarationTarget,
        css: &str,
        origin: SpecifiedOrigin,
        shorthand: Option<&str>,
        references: Vec<String>,
    ) -> Self {
        Self {
            target,
            shorthand: shorthand.map(str::to_owned),
            css: css.trim().to_owned(),
            origin,
            reading: Reading::Deferred,
            references,
        }
    }

    /// What this value sets.
    pub fn target(&self) -> &DeclarationTarget {
        &self.target
    }

    /// The longhand this value sets, or `None` when it declares a custom
    /// property.
    pub fn longhand(&self) -> Option<UiPropertyId> {
        match self.target {
            DeclarationTarget::Longhand(property) => Some(property),
            DeclarationTarget::Custom(_) => None,
        }
    }

    /// The custom property this value declares, or `None` when it sets a
    /// longhand.
    pub fn custom_property(&self) -> Option<&str> {
        match &self.target {
            DeclarationTarget::Custom(name) => Some(name),
            DeclarationTarget::Longhand(_) => None,
        }
    }

    /// The component values, as written.
    pub fn css(&self) -> &str {
        &self.css
    }

    /// Where the component values were written.
    pub fn origin(&self) -> SpecifiedOrigin {
        self.origin
    }

    /// The custom properties the component values read, each named once.
    pub fn references(&self) -> &[String] {
        &self.references
    }

    /// The property name the component values were written under: the
    /// shorthand that writes this longhand, or the name of what is set.
    pub fn written_as(&self) -> &str {
        match (&self.shorthand, &self.target) {
            (Some(shorthand), _) => shorthand,
            (None, DeclarationTarget::Custom(name)) => name,
            (None, DeclarationTarget::Longhand(property)) => registry::longhand_css_name(*property)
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

    /// The component values with every `var()` replaced by the token stream
    /// its custom property stands for.
    pub fn substituted(
        &self,
        environment: &CustomProperties,
    ) -> Result<Cow<'_, str>, StyleDiagnostic> {
        if self.references.is_empty() {
            return Ok(Cow::Borrowed(&self.css));
        }
        custom::substitute(&self.css, &mut |name| {
            environment.get(name).map(str::to_owned)
        })
        .map(Cow::Owned)
        .map_err(|error| match error {
            SubstitutionError::Unresolved(name) => {
                self.refused(StyleRefusal::UnresolvedReference(name))
            }
            SubstitutionError::Malformed => self.refused(StyleRefusal::UnsupportedValue),
        })
    }

    /// The typed value this declaration gives its longhand.
    ///
    /// A value already read where it was written costs nothing here. A
    /// deferred value has its `var()` references substituted from
    /// `environment`, its `env()` values answered and its element-dependent
    /// units resolved against `context`, and is then read with the grammar of
    /// the name it was written under; a grammar that refuses the result says
    /// so.
    ///
    /// The order is the one the author can rely on: a custom property may
    /// stand for an `env()`, and an `env()` may answer with a font-relative or
    /// viewport-relative length, so each step reads what the one before it
    /// wrote.
    pub fn compute(
        &self,
        environment: &CustomProperties,
        context: &units::Context,
    ) -> Result<ComputedValue<'_>, StyleDiagnostic> {
        match &self.reading {
            Reading::Parsed(parsed) => Ok(ComputedValue {
                value: Cow::Borrowed(parsed),
                dependencies: units::Dependencies::default(),
            }),
            Reading::Deferred => {
                let substituted = self.substituted(environment)?;
                let (answered, read_safe_area) = env::substitute(&substituted, context.safe_area)
                    .map_err(|error| match error {
                    EnvError::Unknown(name) => {
                        self.refused(StyleRefusal::UnknownEnvironmentValue(name))
                    }
                    EnvError::Malformed => self.refused(StyleRefusal::UnsupportedValue),
                })?;
                let (css, dependencies) = units::resolve(&answered, context)
                    .map_err(|_| self.refused(StyleRefusal::UnsupportedValue))?;
                self.read(&css)
                    .map(|value| ComputedValue {
                        value: Cow::Owned(value),
                        dependencies: dependencies.with_safe_area(read_safe_area),
                    })
                    .ok_or_else(|| self.refused(StyleRefusal::UnsupportedValue))
            }
        }
    }

    /// Read `css` with the grammar of the name the component values were
    /// written under, and take the part that sets this longhand.
    fn read(&self, css: &str) -> Option<CssProperty> {
        let property = self.longhand()?;
        parse_property_value(self.written_as(), css)
            .ok()?
            .into_iter()
            .find(|value| value.id() == property)
    }

    /// This value, as the diagnostic that says the cascade refused it.
    fn refused(&self, refusal: StyleRefusal) -> StyleDiagnostic {
        StyleDiagnostic {
            target: self.target.clone(),
            written_as: self.written_as().to_owned(),
            value: self.css.clone(),
            origin: self.origin,
            refusal,
        }
    }
}

/// What the cascade got from one winning declaration.
///
/// The typed value is what the longhand takes. The dependencies are what about
/// the element the reading needed, so a change to that restyles the elements
/// whose values used it and nothing else.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputedValue<'a> {
    /// The typed value the declaration gives its longhand.
    pub value: Cow<'a, CssProperty>,
    /// The element-dependent units the value was read with.
    pub dependencies: units::Dependencies,
}

/// The declarations `name: css` writes.
///
/// A value that names a custom property is valid wherever it is written, and
/// what it sets is only known once the environment substitutes it: a shorthand
/// written that way declares every longhand it can write, each carrying the
/// whole value, and each takes its own part of it when it is read.
pub(crate) fn declarations(
    name: &str,
    css: &str,
    origin: SpecifiedOrigin,
    important: bool,
) -> Result<Vec<Declaration>, PropertyError> {
    let references = custom::references(css).map_err(|_| PropertyError::UnsupportedValue)?;
    let asks_the_surface = env::uses(css).map_err(|_| PropertyError::UnsupportedValue)?;
    if name.starts_with("--") {
        let target = DeclarationTarget::Custom(name.to_owned());
        let value = SpecifiedValue::deferred(target, css, origin, None, references);
        return Ok(vec![Declaration { value, important }]);
    }
    let shorthand = registry::is_shorthand(name).then_some(name);
    // Component values that read no custom property, ask the surface nothing
    // and use no element-dependent unit say the same thing for every element,
    // so they are read where they are written. Where they were written does not
    // change that: a runtime override is refused at the surface that wrote it
    // for exactly the values an author would have been refused for at compile
    // time.
    if references.is_empty() && !asks_the_surface && !units::dependencies(css).any() {
        return Ok(parse_property_value(name, css)?
            .into_iter()
            .map(|parsed| Declaration {
                value: SpecifiedValue::read_here(css, origin, shorthand, parsed),
                important,
            })
            .collect());
    }
    let longhands = match registry::longhand_id(name) {
        Some(property) => vec![property],
        None if shorthand.is_some() => registry::shorthand_longhands(name),
        None => return Err(PropertyError::Unknown),
    };
    Ok(longhands
        .into_iter()
        .map(|property| Declaration {
            value: SpecifiedValue::deferred(
                DeclarationTarget::Longhand(property),
                css,
                origin,
                shorthand,
                references.clone(),
            ),
            important,
        })
        .collect())
}

/// Why a runtime style override wrote nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationRefusal {
    /// The name is neither a canonical longhand nor a shorthand, so there is no
    /// grammar to write it with.
    UnknownProperty,
    /// The grammar refused the component values.
    UnsupportedValue,
}

/// The declarations a runtime style override writes.
///
/// A runtime override is a specified value like any other, and it is read where
/// the same value authored inline would be read: a value that says the same
/// thing for every element is read here, so the surface that wrote it is told
/// what the grammar refuses instead of waiting for a change the cascade would
/// drop. One that reads a custom property or an element-dependent unit is read
/// when it wins its longhand, against the element it applies to, and what the
/// cascade cannot read then is reported as a diagnostic.
pub fn presentation_declarations(
    name: &str,
    value: &str,
) -> Result<Vec<Declaration>, PresentationRefusal> {
    let (css, important) = split_important(value);
    declarations(name, css, SpecifiedOrigin::Presentation, important).map_err(|error| match error {
        PropertyError::Unknown => PresentationRefusal::UnknownProperty,
        PropertyError::UnsupportedValue => PresentationRefusal::UnsupportedValue,
    })
}

/// Why the cascade refused a winning declaration's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StyleRefusal {
    /// The grammar does not accept the component values.
    UnsupportedValue,
    /// A `var()` names a custom property that stands for nothing, and gives no
    /// fallback to use instead.
    UnresolvedReference(String),
    /// An `env()` names a value this runtime does not report, and gives no
    /// fallback to use instead.
    UnknownEnvironmentValue(String),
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
        value: SpecifiedValue::read_here("", SpecifiedOrigin::Presentation, None, property),
        important: false,
    }
}

/// A winning declaration whose value the cascade could not read.
///
/// The declaration is dropped exactly as a value the parser refuses is
/// dropped, so the longhand keeps the value it inherited or its initial one.
/// The diagnostic says what lost its value, what was written for it, and
/// where, so nothing is refused in silence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleDiagnostic {
    /// What the refused declaration was setting.
    pub target: DeclarationTarget,
    /// The property name the refused value was written under.
    pub written_as: String,
    /// The component values that were refused.
    pub value: String,
    /// Where they were written.
    pub origin: SpecifiedOrigin,
    /// Why they were refused.
    pub refusal: StyleRefusal,
}

impl fmt::Display for StyleDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.refusal {
            StyleRefusal::UnsupportedValue => write!(
                f,
                "unsupported value for `{}`: `{}`",
                self.written_as, self.value
            )?,
            StyleRefusal::UnresolvedReference(name) => write!(
                f,
                "unresolved `var({name})` for `{}`: `{}`",
                self.written_as, self.value
            )?,
            StyleRefusal::UnknownEnvironmentValue(name) => write!(
                f,
                "unreported `env({name})` for `{}`: `{}`",
                self.written_as, self.value
            )?,
        }
        if let DeclarationTarget::Longhand(property) = &self.target {
            if let Some(name) = registry::longhand_css_name(*property) {
                if name != self.written_as {
                    write!(f, " (sets `{name}`)")?;
                }
            }
        }
        write!(f, ", written at {}", self.origin)
    }
}

#[cfg(test)]
#[path = "tests/specified/mod.rs"]
mod tests;
