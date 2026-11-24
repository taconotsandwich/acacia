//! What a run of an element's text is drawn in when a script names a class
//! for it.
//!
//! A text range carries a class name rather than a style, so the look of a
//! syntax colour or a spelling mark is authored where every other look is:
//! in the document's stylesheet, as a rule whose selector is that class and
//! nothing else. A run has no box, so only what can change inside a line is
//! taken from the rule -- the colour, the weight and the decoration -- and a
//! class that sets anything else is refused rather than half applied.

use std::fmt;

use crate::parser::Stylesheet;
use crate::property::{
    Color, ColorOrCurrent, CssProperty, TextDecorationLine, TextDecorationStyle,
    TextDecorationThickness,
};
use crate::specified::Declaration;

/// What a range class says about the run it is put on. Each field is what a
/// rule declared, or `None` when no rule declared it and the run keeps what
/// the rest of the text has.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RangeClass {
    pub color: Option<Color>,
    pub font_weight: Option<u16>,
    pub text_decoration_line: Option<TextDecorationLine>,
    pub text_decoration_color: Option<ColorOrCurrent>,
    pub text_decoration_style: Option<TextDecorationStyle>,
    pub text_decoration_thickness: Option<TextDecorationThickness>,
}

/// Why a class cannot be put on a range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RangeClassError {
    /// No rule outside a `@media` or `@container` block selects the class on
    /// its own.
    Unknown(String),
    /// A rule for the class sets a property a run cannot carry, named as it
    /// was written.
    Refused { class: String, property: String },
    /// A rule for the class gives a colour, weight or decoration a value that
    /// is only read against an element, as a `var()` is, and a run is not one.
    Deferred { class: String, property: String },
}

impl fmt::Display for RangeClassError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(class) => write!(f, "no rule selects the text range class `.{class}`"),
            Self::Refused { class, property } => write!(
                f,
                "the text range class `.{class}` sets `{property}`; a range takes only \
                 color, font-weight and text-decoration"
            ),
            Self::Deferred { class, property } => write!(
                f,
                "the text range class `.{class}` gives `{property}` a value only an element \
                 can resolve"
            ),
        }
    }
}

impl RangeClass {
    /// What `class` says in `stylesheets`, every rule that selects it on its
    /// own applied in the order the sheets give them, a later declaration
    /// winning over an earlier one as the cascade has it for selectors of
    /// equal weight.
    pub fn resolve(stylesheets: &[Stylesheet], class: &str) -> Result<Self, RangeClassError> {
        let mut resolved = Self::default();
        let mut found = false;
        let rules = stylesheets.iter().flat_map(|sheet| sheet.rules.iter());
        for rule in rules.filter(|rule| rule.condition.is_none() && rule.containers.is_empty()) {
            if !rule
                .selectors
                .iter()
                .any(|selector| selector.bare_class() == Some(class))
            {
                continue;
            }
            found = true;
            for declaration in &rule.declarations {
                resolved.apply(class, declaration)?;
            }
        }
        if found {
            Ok(resolved)
        } else {
            Err(RangeClassError::Unknown(class.to_owned()))
        }
    }

    fn apply(&mut self, class: &str, declaration: &Declaration) -> Result<(), RangeClassError> {
        let property = || declaration.value.written_as().to_owned();
        match declaration.parsed() {
            Some(CssProperty::Color(color)) => self.color = Some(*color),
            Some(CssProperty::FontWeight(weight)) => self.font_weight = Some(*weight),
            Some(CssProperty::TextDecorationLine(line)) => self.text_decoration_line = Some(*line),
            Some(CssProperty::TextDecorationColor(color)) => {
                self.text_decoration_color = Some(*color)
            }
            Some(CssProperty::TextDecorationStyle(style)) => {
                self.text_decoration_style = Some(*style)
            }
            Some(CssProperty::TextDecorationThickness(thickness)) => {
                self.text_decoration_thickness = Some(*thickness)
            }
            None if carried(declaration) => {
                return Err(RangeClassError::Deferred {
                    class: class.to_owned(),
                    property: property(),
                });
            }
            _ => {
                return Err(RangeClassError::Refused {
                    class: class.to_owned(),
                    property: property(),
                });
            }
        }
        Ok(())
    }
}

/// Whether `declaration` sets one of the longhands a run carries.
fn carried(declaration: &Declaration) -> bool {
    declaration
        .longhand()
        .and_then(crate::longhand_css_name)
        .is_some_and(|name| {
            matches!(
                name,
                "color"
                    | "font-weight"
                    | "text-decoration-line"
                    | "text-decoration-color"
                    | "text-decoration-style"
                    | "text-decoration-thickness"
            )
        })
}

#[cfg(test)]
#[path = "tests/range_class.rs"]
mod tests;
