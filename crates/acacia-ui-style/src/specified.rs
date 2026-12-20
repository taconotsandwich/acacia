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
use std::sync::LazyLock;

use acacia_text::Direction;
use acacia_ui_api::UIPropertyId;
use serde::{Deserialize, Serialize};

use crate::custom::{self, CustomProperties, SubstitutionError};
use crate::env::{self, EnvError};
use crate::parser::{CssLocation, PropertyError, parse_property_value};
use crate::property::CssProperty;
use crate::property::registry;
use crate::units;

static INLINE_FLIP_PAIRS: LazyLock<[(UIPropertyId, UIPropertyId); 6]> = LazyLock::new(|| {
    let id = |name| registry::longhand_id(name).unwrap_or_else(|| panic!("`{name}` is a longhand"));
    [
        (id("left"), id("right")),
        (id("margin-left"), id("margin-right")),
        (id("padding-left"), id("padding-right")),
        (id("border-left-width"), id("border-right-width")),
        (id("border-left-style"), id("border-right-style")),
        (id("border-left-color"), id("border-right-color")),
    ]
});

/// What a declaration sets.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeclarationTarget {
    /// A canonical longhand, which has a grammar and a computed value.
    Longhand(UIPropertyId),
    /// A custom property, which has neither: it holds the token stream a
    /// `var()` puts into a declaration that does.
    Custom(String),
    /// A custom material property (`material-<name>`), holding an `acacia_value::Value`.
    MaterialProperty(String),
}

/// Where a specified value was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpecifiedOrigin {
    /// Authored CSS, at this position in the source it was parsed from.
    Authored(CssLocation),
}

impl fmt::Display for SpecifiedOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SpecifiedOrigin::Authored(location) => {
                write!(f, "line {}, column {}", location.line, location.column)
            }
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
    pub fn longhand(&self) -> Option<UIPropertyId> {
        self.value.longhand()
    }

    /// The typed value this declaration was read as before the cascade ran, or
    /// `None` when reading it waits until the declaration wins.
    pub fn parsed(&self) -> Option<&CssProperty> {
        self.value.parsed()
    }

    /// Replace a custom property declaration's value with a finite numeric
    /// literal, reporting whether the declaration changed.
    pub fn set_custom_property_number(&mut self, value: f64) -> bool {
        if !value.is_finite() || !matches!(self.value.target, DeclarationTarget::Custom(_)) {
            return false;
        }
        let normalized = if value == 0.0 { 0.0 } else { value };
        let formatted = normalized.to_string();
        if self.value.css == formatted
            && matches!(self.value.reading, Reading::Deferred)
            && self.value.references.is_empty()
        {
            return false;
        }
        self.value.css = formatted;
        self.value.reading = Reading::Deferred;
        self.value.references.clear();
        true
    }

    /// Append `<name>: <value>` (with ` !important` when set) to `output` when
    /// this declaration targets a custom property, reporting whether anything
    /// was written.
    pub fn write_custom_property(&self, output: &mut String) -> bool {
        let Some(name) = self.value.custom_property() else {
            return false;
        };
        output.push_str(name);
        output.push_str(": ");
        output.push_str(&self.value.css);
        if self.important {
            output.push_str(" !important");
        }
        true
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

/// A CSS-wide keyword that applies uniformly across properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CssWideKeyword {
    Initial,
    Inherit,
    Unset,
    Revert,
}

/// Parse `css` if the entire value is one CSS-wide keyword.
pub(crate) fn parse_css_wide_keyword(css: &str) -> Option<CssWideKeyword> {
    let mut parser = cssparser::Parser::new(css);
    let ident = parser.expect_ident().ok()?;
    let keyword = if ident.eq_ignore_ascii_case("initial") {
        CssWideKeyword::Initial
    } else if ident.eq_ignore_ascii_case("inherit") {
        CssWideKeyword::Inherit
    } else if ident.eq_ignore_ascii_case("unset") {
        CssWideKeyword::Unset
    } else if ident.eq_ignore_ascii_case("revert") {
        CssWideKeyword::Revert
    } else {
        return None;
    };
    parser.expect_exhausted().ok()?;
    Some(keyword)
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
    /// A custom material property parsed eagerly where written.
    MaterialValue(acacia_value::Value),
    /// One of the CSS-wide keywords resolved against inheritance/origin rules.
    WideKeyword(CssWideKeyword),
}

impl SpecifiedValue {
    /// A value the style parser read where it was written.
    fn read_here(css: &str, origin: SpecifiedOrigin, shorthand: Option<&str>, parsed: CssProperty) -> Self {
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

    fn material_here(
        written_as: &str,
        property: &str,
        css: &str,
        origin: SpecifiedOrigin,
        value: acacia_value::Value,
    ) -> Self {
        Self {
            target: DeclarationTarget::MaterialProperty(property.to_owned()),
            shorthand: Some(written_as.to_owned()),
            css: css.trim().to_owned(),
            origin,
            reading: Reading::MaterialValue(value),
            references: Vec::new(),
        }
    }

    fn wide_keyword(
        target: DeclarationTarget,
        css: &str,
        origin: SpecifiedOrigin,
        shorthand: Option<&str>,
        keyword: CssWideKeyword,
    ) -> Self {
        Self {
            target,
            shorthand: shorthand.map(str::to_owned),
            css: css.trim().to_owned(),
            origin,
            reading: Reading::WideKeyword(keyword),
            references: Vec::new(),
        }
    }

    /// The CSS-wide keyword this value carries, if any.
    pub(crate) fn wide_keyword_kind(&self) -> Option<CssWideKeyword> {
        match self.reading {
            Reading::WideKeyword(keyword) => Some(keyword),
            _ => None,
        }
    }

    /// If this deferred declaration uses `var()` and substitutes to a single
    /// CSS-wide keyword (CSS Variables 1 § 3), return that keyword.
    pub(crate) fn substituted_wide_keyword(&self, environment: &CustomProperties) -> Option<CssWideKeyword> {
        if !matches!(self.reading, Reading::Deferred) || self.references.is_empty() {
            return None;
        }
        let substituted = self.substituted(environment).ok()?;
        parse_css_wide_keyword(&substituted)
    }

    /// The longhand this value sets, or `None` when it declares a custom
    /// or material property.
    pub fn longhand(&self) -> Option<UIPropertyId> {
        match self.target {
            DeclarationTarget::Longhand(property) => Some(property),
            DeclarationTarget::Custom(_) | DeclarationTarget::MaterialProperty(_) => None,
        }
    }

    /// The custom property this value declares, or `None` otherwise.
    pub fn custom_property(&self) -> Option<&str> {
        match &self.target {
            DeclarationTarget::Custom(name) => Some(name),
            DeclarationTarget::Longhand(_) | DeclarationTarget::MaterialProperty(_) => None,
        }
    }

    /// The material property name (`material-<name>` stripped), or `None` otherwise.
    pub fn material_property(&self) -> Option<&str> {
        match &self.target {
            DeclarationTarget::MaterialProperty(name) => Some(name),
            DeclarationTarget::Longhand(_) | DeclarationTarget::Custom(_) => None,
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
            (None, DeclarationTarget::MaterialProperty(name)) => name,
            (None, DeclarationTarget::Longhand(property)) => {
                registry::longhand_css_name(*property).expect("a specified value sets a canonical longhand")
            }
        }
    }

    /// The typed value this value was read as before the cascade ran, or
    /// `None` when reading it waits until the declaration wins.
    pub fn parsed(&self) -> Option<&CssProperty> {
        match &self.reading {
            Reading::Parsed(parsed) => Some(parsed),
            Reading::Deferred | Reading::MaterialValue(_) | Reading::WideKeyword(_) => None,
        }
    }

    /// The component values with every `var()` replaced by the token stream
    /// its custom property stands for.
    pub fn substituted(&self, environment: &CustomProperties) -> Result<Cow<'_, str>, Box<StyleDiagnostic>> {
        if self.references.is_empty() {
            return Ok(Cow::Borrowed(&self.css));
        }
        custom::substitute(&self.css, &mut |name| environment.get(name).map(str::to_owned))
            .map(Cow::Owned)
            .map_err(|error| match error {
                SubstitutionError::Unresolved(name) => self.refused(StyleRefusal::UnresolvedReference(name)),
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
    fn resolve_deferred(
        &self,
        environment: &CustomProperties,
        context: &units::Context,
    ) -> Result<(String, units::UnitDependencies), Box<StyleDiagnostic>> {
        let substituted = self.substituted(environment)?;
        let (answered, reads) = env::substitute(&substituted, context.safe_area, context.keyboard_inset_bottom)
            .map_err(|error| match error {
                EnvError::Unknown(name) => self.refused(StyleRefusal::UnknownEnvironmentValue(name)),
                EnvError::Malformed => self.refused(StyleRefusal::UnsupportedValue),
            })?;
        let (css, dependencies) =
            units::resolve(&answered, context).map_err(|_| self.refused(StyleRefusal::UnsupportedValue))?;
        Ok((
            css.into_owned(),
            dependencies
                .with_safe_area(reads.safe_area)
                .with_keyboard_inset(reads.keyboard_inset),
        ))
    }

    pub fn compute(
        &self,
        environment: &CustomProperties,
        context: &units::Context,
    ) -> Result<ComputedValue<'_>, Box<StyleDiagnostic>> {
        self.compute_with_color(environment, context, acacia_core::Color::BLACK)
    }

    pub(crate) fn compute_with_color(
        &self,
        environment: &CustomProperties,
        context: &units::Context,
        current_color: acacia_core::Color,
    ) -> Result<ComputedValue<'_>, Box<StyleDiagnostic>> {
        match &self.reading {
            Reading::Parsed(parsed) => Ok(ComputedValue {
                value: Cow::Borrowed(parsed),
                dependencies: units::UnitDependencies::default(),
            }),
            Reading::Deferred => {
                if !self.references.is_empty()
                    && let Ok(substituted) = self.substituted(environment)
                    && let Some(keyword) = parse_css_wide_keyword(&substituted)
                {
                    if keyword == CssWideKeyword::Initial {
                        let property = self
                            .longhand()
                            .and_then(registry::descriptor)
                            .ok_or_else(|| self.refused(StyleRefusal::UnsupportedValue))?;
                        return Ok(ComputedValue {
                            value: Cow::Owned(property.initial_property()),
                            dependencies: units::UnitDependencies::default(),
                        });
                    }
                    return Err(self.refused(StyleRefusal::UnsupportedValue));
                }
                let (css, dependencies) = self.resolve_deferred(environment, context)?;
                let parsed = self
                    .read(&css)
                    .or_else(|| {
                        let resolved = crate::parser::color::substitute_currentcolor(
                            &css,
                            &crate::parser::color::format_resolved_color(current_color),
                        )?;
                        self.read(&resolved)
                    })
                    .ok_or_else(|| self.refused(StyleRefusal::UnsupportedValue))?;
                Ok(ComputedValue {
                    value: Cow::Owned(parsed),
                    dependencies,
                })
            }
            Reading::MaterialValue(_) => Err(self.refused(StyleRefusal::UnsupportedValue)),
            Reading::WideKeyword(CssWideKeyword::Initial) => {
                let property = self
                    .longhand()
                    .and_then(registry::descriptor)
                    .ok_or_else(|| self.refused(StyleRefusal::UnsupportedValue))?;
                Ok(ComputedValue {
                    value: Cow::Owned(property.initial_property()),
                    dependencies: units::UnitDependencies::default(),
                })
            }
            Reading::WideKeyword(_) => Err(self.refused(StyleRefusal::UnsupportedValue)),
        }
    }

    /// Resolve a `material-<prop>` declaration's property name and runtime value.
    pub fn compute_material_property(
        &self,
        environment: &CustomProperties,
        context: &units::Context,
    ) -> Result<(&str, Cow<'_, acacia_value::Value>, units::UnitDependencies), Box<StyleDiagnostic>> {
        let Some(property) = self.material_property() else {
            return Err(self.refused(StyleRefusal::UnsupportedValue));
        };
        match &self.reading {
            Reading::MaterialValue(value) => Ok((property, Cow::Borrowed(value), units::UnitDependencies::default())),
            Reading::Deferred => {
                let (css, dependencies) = self.resolve_deferred(environment, context)?;
                crate::parser::advanced::parse_material_property_css(&css)
                    .map(|value| (property, Cow::Owned(value), dependencies))
                    .map_err(|()| self.refused(StyleRefusal::UnsupportedValue))
            }
            Reading::Parsed(_) | Reading::WideKeyword(_) => Err(self.refused(StyleRefusal::UnsupportedValue)),
        }
    }

    /// Resolve and apply this declaration directly onto `style`.
    pub fn apply_to_style(
        &self,
        environment: &CustomProperties,
        context: &units::Context,
        style: &mut crate::computed::ComputedStyle,
    ) -> Result<units::UnitDependencies, Box<StyleDiagnostic>> {
        self.apply_to_style_in_cascade(environment, context, style, None)
    }

    /// Whether this declaration came from a flow-relative inline box or inset
    /// property whose physical left/right edge flips under `direction: rtl`.
    pub(crate) fn is_inline_logical(&self) -> bool {
        matches!(
            self.shorthand.as_deref(),
            Some(
                "inset-inline"
                    | "inset-inline-start"
                    | "inset-inline-end"
                    | "margin-inline"
                    | "margin-inline-start"
                    | "margin-inline-end"
                    | "padding-inline"
                    | "padding-inline-start"
                    | "padding-inline-end"
                    | "border-inline"
                    | "border-inline-start"
                    | "border-inline-end"
                    | "border-inline-width"
                    | "border-inline-style"
                    | "border-inline-color"
                    | "border-inline-start-width"
                    | "border-inline-start-style"
                    | "border-inline-start-color"
                    | "border-inline-end-width"
                    | "border-inline-end-style"
                    | "border-inline-end-color"
            )
        )
    }

    /// The physical target this declaration competes on for an element with
    /// `direction`.
    pub(crate) fn effective_target(&self, direction: Direction) -> Cow<'_, DeclarationTarget> {
        if direction == Direction::Rtl
            && self.is_inline_logical()
            && let DeclarationTarget::Longhand(id) = self.target
        {
            for &(left, right) in INLINE_FLIP_PAIRS.iter() {
                if id == left {
                    return Cow::Owned(DeclarationTarget::Longhand(right));
                }
                if id == right {
                    return Cow::Owned(DeclarationTarget::Longhand(left));
                }
            }
        }
        Cow::Borrowed(&self.target)
    }

    pub(crate) fn apply_to_style_in_cascade(
        &self,
        environment: &CustomProperties,
        context: &units::Context,
        style: &mut crate::computed::ComputedStyle,
        parent_style: Option<&crate::computed::ComputedStyle>,
    ) -> Result<units::UnitDependencies, Box<StyleDiagnostic>> {
        if let Reading::WideKeyword(keyword) = &self.reading {
            self.apply_wide_keyword(*keyword, style, parent_style);
            return Ok(units::UnitDependencies::default());
        }
        if matches!(self.reading, Reading::Deferred) && !self.references.is_empty() {
            let substituted = self.substituted(environment)?;
            if let Some(keyword) = parse_css_wide_keyword(&substituted) {
                self.apply_wide_keyword(keyword, style, parent_style);
                return Ok(units::UnitDependencies::default());
            }
        }
        match &self.target {
            DeclarationTarget::Longhand(_) => {
                let computed = self.compute_with_color(environment, context, style.color)?;
                if style.direction == Direction::Rtl && self.is_inline_logical() {
                    let flipped = match computed.value.as_ref() {
                        CssProperty::Left(value) => CssProperty::Right(*value),
                        CssProperty::Right(value) => CssProperty::Left(*value),
                        CssProperty::MarginLeft(value) => CssProperty::MarginRight(*value),
                        CssProperty::MarginRight(value) => CssProperty::MarginLeft(*value),
                        CssProperty::PaddingLeft(value) => CssProperty::PaddingRight(*value),
                        CssProperty::PaddingRight(value) => CssProperty::PaddingLeft(*value),
                        CssProperty::BorderLeftWidth(value) => CssProperty::BorderRightWidth(*value),
                        CssProperty::BorderRightWidth(value) => CssProperty::BorderLeftWidth(*value),
                        CssProperty::BorderLeftStyle(value) => CssProperty::BorderRightStyle(*value),
                        CssProperty::BorderRightStyle(value) => CssProperty::BorderLeftStyle(*value),
                        CssProperty::BorderLeftColor(value) => CssProperty::BorderRightColor(*value),
                        CssProperty::BorderRightColor(value) => CssProperty::BorderLeftColor(*value),
                        other => other.clone(),
                    };
                    registry::apply(style, &flipped);
                } else {
                    registry::apply(style, &computed.value);
                }
                Ok(computed.dependencies)
            }
            DeclarationTarget::MaterialProperty(_) => {
                let (property, value, dependencies) = self.compute_material_property(environment, context)?;
                style
                    .material_properties
                    .insert(property.to_owned(), value.into_owned());
                Ok(dependencies)
            }
            DeclarationTarget::Custom(_) => Ok(units::UnitDependencies::default()),
        }
    }

    fn apply_wide_keyword(
        &self,
        keyword: CssWideKeyword,
        style: &mut crate::computed::ComputedStyle,
        parent_style: Option<&crate::computed::ComputedStyle>,
    ) {
        match self.effective_target(style.direction).as_ref() {
            DeclarationTarget::Longhand(id) => {
                let Some(descriptor) = registry::descriptor(*id) else {
                    return;
                };
                match keyword {
                    CssWideKeyword::Initial => descriptor.reset_to_initial(style),
                    CssWideKeyword::Inherit => match parent_style {
                        Some(parent) => descriptor.copy_value_from(style, parent),
                        None => descriptor.reset_to_initial(style),
                    },
                    CssWideKeyword::Unset | CssWideKeyword::Revert => {
                        if descriptor.is_inherited() {
                            match parent_style {
                                Some(parent) => descriptor.copy_value_from(style, parent),
                                None => descriptor.reset_to_initial(style),
                            }
                        } else {
                            descriptor.reset_to_initial(style);
                        }
                    }
                }
            }
            DeclarationTarget::MaterialProperty(property) => match keyword {
                CssWideKeyword::Initial | CssWideKeyword::Unset => {
                    style.material_properties.remove(property);
                }
                CssWideKeyword::Inherit | CssWideKeyword::Revert => {
                    if let Some(value) = parent_style.and_then(|parent| parent.material_properties.get(property)) {
                        style.material_properties.insert(property.clone(), value.clone());
                    } else {
                        style.material_properties.remove(property);
                    }
                }
            },
            DeclarationTarget::Custom(_) => {}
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
    fn refused(&self, refusal: StyleRefusal) -> Box<StyleDiagnostic> {
        Box::new(StyleDiagnostic {
            target: self.target.clone(),
            written_as: self.written_as().to_owned(),
            value: self.css.clone(),
            origin: self.origin,
            refusal,
        })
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
    pub dependencies: units::UnitDependencies,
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
        let value = match parse_css_wide_keyword(css) {
            Some(keyword) => SpecifiedValue::wide_keyword(target, css, origin, None, keyword),
            None => SpecifiedValue::deferred(target, css, origin, None, references),
        };
        return Ok(vec![Declaration { value, important }]);
    }
    if let Some(property) = strip_material_property(name) {
        let target = DeclarationTarget::MaterialProperty(property.to_owned());
        if let Some(keyword) = parse_css_wide_keyword(css) {
            let value = SpecifiedValue::wide_keyword(target, css, origin, Some(name), keyword);
            return Ok(vec![Declaration { value, important }]);
        }
        if references.is_empty() && !asks_the_surface && !units::dependencies(css).any() {
            let parsed = crate::parser::advanced::parse_material_property_css(css)
                .map_err(|()| PropertyError::UnsupportedValue)?;
            let value = SpecifiedValue::material_here(name, property, css, origin, parsed);
            return Ok(vec![Declaration { value, important }]);
        }
        let value = SpecifiedValue::deferred(target, css, origin, Some(name), references);
        return Ok(vec![Declaration { value, important }]);
    }
    let shorthand = registry::shorthand_canonical_name(name);
    if let Some(keyword) = parse_css_wide_keyword(css) {
        let longhands = match registry::longhand_id_ascii_ci(name) {
            Some(property) => vec![property],
            None if shorthand.is_some() => registry::shorthand_longhands_ascii_ci(name),
            None => return Err(PropertyError::Unknown),
        };
        return Ok(longhands
            .into_iter()
            .map(|property| {
                let value = if keyword == CssWideKeyword::Initial {
                    let descriptor =
                        registry::descriptor(property).expect("a resolved longhand identifier has a descriptor");
                    SpecifiedValue::read_here(css, origin, shorthand, descriptor.initial_property())
                } else {
                    SpecifiedValue::wide_keyword(DeclarationTarget::Longhand(property), css, origin, shorthand, keyword)
                };
                Declaration { value, important }
            })
            .collect());
    }
    // Component values that read no custom property, ask the surface nothing
    // and use no element-dependent unit say the same thing for every element,
    // so they are read where they are written. Where they were written does not
    // change that: a runtime override is refused at the surface that wrote it
    // for exactly the values an author would have been refused for at compile
    // time.
    if references.is_empty() && !asks_the_surface && !units::dependencies(css).any() {
        match parse_property_value(name, css) {
            Ok(parsed) => {
                return Ok(parsed
                    .into_iter()
                    .map(|parsed| Declaration {
                        value: SpecifiedValue::read_here(css, origin, shorthand, parsed),
                        important,
                    })
                    .collect());
            }
            Err(error) => {
                let Some(probed) = crate::parser::color::substitute_currentcolor(css, "rgb(0, 0, 0)") else {
                    return Err(error);
                };
                // Validate the rest of the property syntax with a placeholder colour, then
                // defer evaluation until cascade resolves the element's `color`.
                parse_property_value(name, &probed)?;
            }
        }
    }
    let longhands = match registry::longhand_id_ascii_ci(name) {
        Some(property) => vec![property],
        None if shorthand.is_some() => registry::shorthand_longhands_ascii_ci(name),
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

/// Extract `<prop>` from `-acacia-material-<prop>` when present and non-empty.
pub(crate) fn strip_material_property(name: &str) -> Option<&str> {
    const PREFIX: &str = "-acacia-material-";
    let prefix = name.get(..PREFIX.len())?;
    if !prefix.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let suffix = &name[PREFIX.len()..];
    (!suffix.is_empty()).then_some(suffix)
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
            StyleRefusal::UnsupportedValue => {
                write!(f, "unsupported value for `{}`: `{}`", self.written_as, self.value)?
            }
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
        if let DeclarationTarget::Longhand(property) = &self.target
            && let Some(name) = registry::longhand_css_name(*property)
            && name != self.written_as
        {
            write!(f, " (sets `{name}`)")?;
        }
        write!(f, ", written at {}", self.origin)
    }
}

#[cfg(test)]
#[path = "tests/specified/mod.rs"]
mod tests;
