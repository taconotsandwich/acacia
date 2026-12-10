//! The property registry: one descriptor per canonical longhand.
//!
//! Every fact about a longhand is written down exactly once, in one row of
//! [`table`]: its stable identifier, its CSS name, the grammar that parses its
//! value, the canonical [`UiPropertyValueKind`]s that value takes, its initial
//! value, whether it inherits, what it damages, how it interpolates, and which
//! editor control edits it. A row's existence is also what makes a property
//! writable at runtime: the presentation surface accepts exactly the longhands
//! this table declares, and checks a written value against that row's own
//! grammar. Parsing, the cascade, inheritance, invalidation, transitions, the
//! presentation surface, and the editor all read those rows; none of them keeps
//! a table of its own and none of them re-parses a CSS string to recover a
//! value the cascade already normalized.
//!
//! Identifiers are explicit numbers, never declaration positions, so inserting
//! a property adds one row and renumbers nothing. They are grouped into
//! reserved ranges by concern, each with spare numbers; [`UI_PROPERTY_BLOCKS`]
//! lists them.
//!
//! Shorthands are absent on purpose. A shorthand is expanded into longhands
//! before the cascade sees it, so it has no identifier and can never be a
//! runtime mutation target. Some CSS shorthands are single longhands here
//! because the engine stores exactly one computed value for them: `overflow`
//! and `transition` have no per-axis or per-part longhands.

use acacia_ui_api::{
    UiKeywordId, UiPropertyAccess, UiPropertyId, UiPropertyValue, UiPropertyValueKind, UiStateProperty,
};
use cssparser::Parser;

use crate::computed::ComputedStyle;
use crate::property::CssProperty;
use crate::property::from_value::{TypedValue, WrittenInPlace};
use crate::property::to_value::UiValueArena;
use acacia_value::Value;

bitflags::bitflags! {
    /// What must be redone when a property's computed value changes.
    ///
    /// A property that damages nothing is still cascaded and stored; it simply
    /// has no cached result to rebuild, because every consumer reads it live
    /// (`cursor` and `pointer-events` are read during hit testing).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct UiDamage: u8 {
        /// Box geometry must be recomputed.
        const LAYOUT = 0x01;
        /// Painted output must be rebuilt.
        const PAINT = 0x02;
        /// A change may be handed to the compositor instead of a repaint while
        /// it is interpolating. Always accompanied by `PAINT`, which is what a
        /// change outside a transition costs.
        const COMPOSITE = 0x04;
    }
}

impl UiDamage {
    /// Nothing cached depends on this property.
    pub const NONE: Self = Self::empty();
}

/// How a property's value moves between two computed values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiInterpolation {
    /// The new value applies at once; nothing is blended.
    Discrete,
    /// A unitless number or angle is blended.
    Number,
    /// A length or percentage is blended. Values with no resolved form for the
    /// current frame (`auto`, a mixed `calc()`) do not start a transition.
    Length,
    /// RGBA channels are blended.
    Color,
    /// A 2D vector or coordinate pair is blended.
    Vector,
    /// A CSS `transform` operation list or matrix decomposition is blended.
    Transform,
    /// A CSS `filter` / `backdrop-filter` operation list is blended.
    Filter,
    /// A CSS shadow (`box-shadow` or `text-shadow`) is blended.
    Shadow,
    /// A CSS `clip-path` basic shape is blended.
    ClipPath,
}

/// The control an editor offers for a property's value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiEditorControl {
    /// One of [`UiPropertyDescriptor::keywords`].
    Keyword,
    /// A CSS length or percentage.
    Length,
    /// A number within an inclusive range.
    Number { min: f32, max: f32 },
    /// A signed integer, or `auto`.
    Integer,
    /// An RGBA color.
    Color,
    /// Free CSS text: a value this grammar accepts but no simpler control
    /// covers (font stacks, urls, lists, positions, shadows, transitions).
    Text,
}

/// The editor controls the rows name, so a range is written down once.
pub mod control {
    use super::UiEditorControl;

    pub const KEYWORD: UiEditorControl = UiEditorControl::Keyword;
    pub const LENGTH: UiEditorControl = UiEditorControl::Length;
    pub const COLOR: UiEditorControl = UiEditorControl::Color;
    pub const TEXT: UiEditorControl = UiEditorControl::Text;
    pub const INTEGER: UiEditorControl = UiEditorControl::Integer;
    /// A fraction of one, such as `opacity`.
    pub const UNIT: UiEditorControl = UiEditorControl::Number { min: 0.0, max: 1.0 };
    /// A non-negative multiplier, such as `flex-grow`.
    pub const FACTOR: UiEditorControl = UiEditorControl::Number {
        min: 0.0,
        max: f32::MAX,
    };
    /// CSS `font-weight`'s numeric range.
    pub const FONT_WEIGHT: UiEditorControl = UiEditorControl::Number { min: 1.0, max: 1000.0 };
}

/// One longhand's value grammar.
pub struct UiGrammar {
    /// Parses this longhand's value into the canonical typed declaration.
    parse: for<'i> fn(&mut Parser<'i>) -> Result<CssProperty, ()>,
    /// The closed keyword set this grammar accepts, in declaration order, or
    /// empty when the grammar is not a keyword set.
    keywords: &'static [&'static str],
    /// Builds this longhand's declaration from a canonical typed value, which
    /// is how a runtime surface writes it without composing CSS text.
    from_value: fn(&TypedValue<'_>) -> Option<CssProperty>,
    /// The canonical typed value that says what a declaration of this longhand
    /// holds: the inverse of `from_value`, and `None` for a declaration no
    /// canonical value describes.
    to_value: for<'a> fn(&'a CssProperty) -> Option<TypedValue<'a>>,
    /// Writes a canonical typed value over a declaration's own payload, where
    /// the payload keeps storage that a new declaration would allocate again.
    write_value: for<'a> fn(&mut CssProperty, &TypedValue<'a>) -> WrittenInPlace,
}

impl UiGrammar {
    /// A grammar that is not a closed keyword set and has no typed form.
    ///
    /// The one row that builds its grammar this way stores a declaration no
    /// canonical value describes, so it declares no value kinds either and the
    /// kind gate refuses a typed write before reaching the conversion.
    pub const fn new(parse: for<'i> fn(&mut Parser<'i>) -> Result<CssProperty, ()>) -> Self {
        Self {
            parse,
            keywords: &[],
            from_value: |_| None,
            to_value: |_| None,
            write_value: |_, _| WrittenInPlace::Rebuild,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UiPropertyParseError {
    #[error("invalid value for CSS property `{property}`")]
    InvalidValue { property: &'static str },
    #[error("trailing input after CSS property `{property}`")]
    TrailingInput { property: &'static str },
}

/// Why a canonical typed value is not a declaration of some longhand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiValueRefusal {
    /// The longhand does not take this payload kind at all.
    WrongKind,
    /// The longhand takes this kind, but not this value: a keyword it does not
    /// accept, a unit the cascade cannot store, or a payload out of range.
    UnsupportedValue,
}

/// How one longhand interpolates, and how a transition reads and writes it.
pub struct UiAnimation {
    kind: UiInterpolation,
    read: fn(&ComputedStyle) -> Option<Value>,
    write: fn(&mut ComputedStyle, &Value),
}

/// Everything the engine knows about one canonical longhand.
pub struct UiPropertyDescriptor {
    id: UiPropertyId,
    name: &'static str,
    grammar: UiGrammar,
    initial: &'static str,
    kinds: &'static [UiPropertyValueKind],
    editor: UiEditorControl,
    damage: UiDamage,
    inherit: Option<fn(&mut ComputedStyle, &ComputedStyle)>,
    animation: Option<UiAnimation>,
    apply: fn(&mut ComputedStyle, &CssProperty),
    /// `apply` over the field's own storage, reporting whether the field
    /// changed; absent where the row states how it is written.
    assign: Option<fn(&mut ComputedStyle, &CssProperty) -> bool>,
    changed: fn(&ComputedStyle, &ComputedStyle) -> bool,
    /// The declaration that would write what a computed style holds for this
    /// longhand: the inverse of `apply`, absent where the style keeps nothing
    /// a declaration could be rebuilt from.
    read: Option<fn(&ComputedStyle) -> CssProperty>,
}

impl UiPropertyDescriptor {
    /// This longhand's stable identifier.
    pub fn id(&self) -> UiPropertyId {
        self.id
    }

    /// This longhand's CSS name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Parse a value for this longhand into the canonical typed declaration.
    pub fn parse<'i>(&self, input: &mut Parser<'i>) -> Result<CssProperty, UiPropertyParseError> {
        (self.grammar.parse)(input).map_err(|()| UiPropertyParseError::InvalidValue { property: self.name })
    }

    /// Parse a complete authored value, rejecting trailing junk.
    pub fn parse_value(&self, value: &str) -> Result<CssProperty, UiPropertyParseError> {
        let mut parser = cssparser::Parser::new(value);
        let parsed = self.parse(&mut parser)?;
        parser
            .expect_exhausted()
            .map_err(|_| UiPropertyParseError::TrailingInput { property: self.name })?;
        Ok(parsed)
    }

    /// The keywords this longhand accepts, in declaration order. Empty when
    /// its grammar is not a closed keyword set.
    pub fn keywords(&self) -> &'static [&'static str] {
        self.grammar.keywords
    }

    /// The identifier of `spelling`, when this longhand accepts that keyword.
    pub fn keyword_id(&self, spelling: &str) -> Option<UiKeywordId> {
        self.keywords()
            .contains(&spelling)
            .then(|| UiKeywordId::from_spelling(spelling))
    }

    /// Whether this longhand accepts `keyword`.
    ///
    /// A keyword identifier is derived from its spelling and shared by every
    /// property that accepts that spelling, so this -- not the identifier
    /// itself -- is what says `flex-start` is a `justify-content` value and
    /// not a `width` one.
    pub fn accepts_keyword(&self, keyword: UiKeywordId) -> bool {
        self.keywords()
            .iter()
            .any(|spelling| UiKeywordId::from_spelling(spelling) == keyword)
    }

    /// Build this longhand's declaration from a canonical typed value.
    ///
    /// `arena` holds the bytes a string payload refers to; a value with no
    /// arena-backed payload ignores it. Nothing here parses CSS: the row's
    /// declared kinds decide which payloads are admissible, its keyword list
    /// decides which keywords are, and its grammar's typed conversion turns
    /// the payload into the declaration the cascade stores.
    pub fn declaration_from_value(&self, value: &UiPropertyValue, arena: &[u8]) -> Result<CssProperty, UiValueRefusal> {
        if !self.kinds.contains(&value.kind()) {
            return Err(UiValueRefusal::WrongKind);
        }
        let typed = TypedValue::resolve(value, arena).ok_or(UiValueRefusal::UnsupportedValue)?;
        if let TypedValue::Keyword(keyword) = typed
            && !self.accepts_keyword(keyword)
        {
            return Err(UiValueRefusal::UnsupportedValue);
        }
        let declaration = (self.grammar.from_value)(&typed).ok_or(UiValueRefusal::UnsupportedValue)?;
        if matches!(&declaration,
            CssProperty::TransitionDuration(values) | CssProperty::AnimationDuration(values)
                if values.iter().any(|seconds| *seconds < 0.0))
        {
            return Err(UiValueRefusal::UnsupportedValue);
        }
        Ok(declaration)
    }

    /// Write a canonical typed value over `declaration`, a declaration of this
    /// longhand, keeping the storage its payload already has, and say whether
    /// that changed it.
    ///
    /// `None` when the payload keeps no storage worth reusing, which leaves
    /// `declaration` as it was: build a new one with
    /// [`Self::declaration_from_value`] instead.
    pub fn write_value_into(
        &self,
        declaration: &mut CssProperty,
        value: &UiPropertyValue,
        arena: &[u8],
    ) -> Option<Result<bool, UiValueRefusal>> {
        if declaration.id() != self.id {
            return None;
        }
        if !self.kinds.contains(&value.kind()) {
            return Some(Err(UiValueRefusal::WrongKind));
        }
        let Some(typed) = TypedValue::resolve(value, arena) else {
            return Some(Err(UiValueRefusal::UnsupportedValue));
        };
        if let TypedValue::Keyword(keyword) = typed
            && !self.accepts_keyword(keyword)
        {
            return Some(Err(UiValueRefusal::UnsupportedValue));
        }
        match (self.grammar.write_value)(declaration, &typed) {
            WrittenInPlace::Written(changed) => Some(Ok(changed)),
            WrittenInPlace::Refused => Some(Err(UiValueRefusal::UnsupportedValue)),
            WrittenInPlace::Rebuild => None,
        }
    }

    /// What `style` holds for this longhand, as a canonical typed value.
    ///
    /// The inverse of [`Self::declaration_from_value`]: a value this answers,
    /// written back, leaves the style as it was. Anything the value refers to
    /// is pushed into `out`. `None` where the row cannot be read at all, and
    /// where what the style holds has no canonical form -- a transition that
    /// names `all`, a gradient aimed at a corner -- because the typed surface
    /// has no way to say it, in either direction.
    pub fn value_of(&self, style: &ComputedStyle, out: &mut impl UiValueArena) -> Option<UiPropertyValue> {
        let declaration = (self.read?)(style);
        let value = (self.grammar.to_value)(&declaration)?.write(out)?;
        self.kinds.contains(&value.kind()).then_some(value)
    }

    /// This longhand's initial value, in the syntax its own grammar accepts.
    pub fn initial(&self) -> &'static str {
        self.initial
    }

    /// The canonical typed payloads this longhand's value takes.
    ///
    /// Empty for the few longhands whose computed value has no
    /// [`UiPropertyValueKind`] yet; those are pinned by test so the set can only
    /// shrink.
    pub fn value_kinds(&self) -> &'static [UiPropertyValueKind] {
        self.kinds
    }

    /// What may be done with this longhand from outside the cascade.
    ///
    /// Nothing is declared twice: a longhand whose value has a canonical kind
    /// can be written as that kind and cleared back to the cascade, and read
    /// as it where the row can say what a computed style holds; one the row
    /// says how to interpolate can be animated. No longhand is driven by a
    /// binding.
    pub fn access(&self) -> UiPropertyAccess {
        let mut access = UiPropertyAccess::NONE;
        if !self.kinds.is_empty() {
            access = access.with(UiPropertyAccess::WRITE).with(UiPropertyAccess::CLEAR);
            if self.read.is_some() {
                access = access.with(UiPropertyAccess::READ);
            }
        }
        if self.animation.is_some() {
            access = access.with(UiPropertyAccess::ANIMATE);
        }
        access
    }

    /// The control an editor offers for this longhand.
    pub fn editor_control(&self) -> UiEditorControl {
        self.editor
    }

    /// Whether this longhand inherits from the parent element.
    pub fn is_inherited(&self) -> bool {
        self.inherit.is_some()
    }

    /// What must be redone when this longhand's computed value changes.
    pub fn damage(&self) -> UiDamage {
        self.damage
    }

    /// How this longhand's value moves between two computed values.
    pub fn interpolation(&self) -> UiInterpolation {
        match &self.animation {
            Some(animation) => animation.kind,
            None => UiInterpolation::Discrete,
        }
    }

    /// Apply one parsed declaration of this longhand to a computed style.
    pub fn apply(&self, style: &mut ComputedStyle, value: &CssProperty) {
        (self.apply)(style, value);
    }

    /// Apply one parsed declaration of this longhand to a computed style and
    /// say whether that changed what the style holds for it.
    ///
    /// A row that writes its own field compares and writes it in place, so a
    /// value with heap storage keeps the storage it already has.
    pub fn apply_changed(&self, style: &mut ComputedStyle, value: &CssProperty) -> bool {
        if let Some(assign) = self.assign {
            return assign(style, value);
        }
        let before = self.computed_declaration(style);
        self.apply(style, value);
        before != self.computed_declaration(style)
    }

    /// The declaration that writes what `style` holds for this longhand.
    /// Applying it restores this field without copying unrelated style state.
    /// `None` where the row cannot be read.
    pub fn computed_declaration(&self, style: &ComputedStyle) -> Option<CssProperty> {
        self.read.map(|read| read(style))
    }

    /// Whether this longhand's computed value differs between two styles.
    pub fn changed(&self, old: &ComputedStyle, new: &ComputedStyle) -> bool {
        (self.changed)(old, new)
    }

    /// Copy this longhand from `parent` when it inherits; otherwise leave
    /// `child` holding its initial value.
    pub fn inherit(&self, child: &mut ComputedStyle, parent: &ComputedStyle) {
        if let Some(inherit) = self.inherit {
            inherit(child, parent);
        }
    }

    /// This longhand's current value as something a transition can move, when
    /// it interpolates and has a value to move this frame.
    pub fn animatable_value(&self, style: &ComputedStyle) -> Option<Value> {
        (self.animation.as_ref()?.read)(style)
    }

    /// Write an interpolated value back onto a computed style.
    pub fn set_animatable_value(&self, style: &mut ComputedStyle, value: &Value) {
        if let Some(animation) = &self.animation {
            (animation.write)(style, value);
        }
    }

    /// This longhand's current value encoded for `@keyframes` playback,
    /// including discrete longhands (which stay `None` for transitions).
    pub fn keyframe_value(&self, style: &ComputedStyle) -> Option<Value> {
        if self.interpolation() != UiInterpolation::Discrete {
            self.animatable_value(style)
        } else {
            self.computed_declaration(style)
                .and_then(|decl| crate::animation::discrete::encode_property(&decl))
        }
    }

    /// Write a sampled `@keyframes` value onto `style`, handling both
    /// continuously interpolated and 50%-flipped discrete longhands.
    pub fn set_keyframe_value(&self, style: &mut ComputedStyle, value: &Value) {
        if self.interpolation() != UiInterpolation::Discrete {
            self.set_animatable_value(style, value);
        } else if let Some(decl) = crate::animation::discrete::decode_property(value) {
            self.apply(style, &decl);
        }
    }

    /// The canonical declaration representing this longhand's initial value.
    pub(crate) fn initial_property(&self) -> CssProperty {
        (self
            .read
            .expect("every longhand descriptor can read its computed value"))(&INITIAL_STYLE)
    }

    /// Copy this longhand's computed value from `src` onto `dst`.
    pub(crate) fn copy_value_from(&self, dst: &mut ComputedStyle, src: &ComputedStyle) {
        if let Some(read) = self.read {
            (self.apply)(dst, &read(src));
        } else if let Some(inherit) = self.inherit {
            inherit(dst, src);
        }
    }

    /// Reset this longhand on `style` to its initial value.
    pub(crate) fn reset_to_initial(&self, style: &mut ComputedStyle) {
        self.copy_value_from(style, &INITIAL_STYLE);
    }
}

static INITIAL_STYLE: std::sync::LazyLock<ComputedStyle> = std::sync::LazyLock::new(ComputedStyle::default);

// ---------------------------------------------------------------------------
// Row expansion
// ---------------------------------------------------------------------------

mod blocks;
#[macro_use]
mod rows;

pub use blocks::{UI_PROPERTY_BLOCKS, UiPropertyBlock};

mod table;

// ---------------------------------------------------------------------------
// Lookup
// ---------------------------------------------------------------------------

/// Every canonical longhand's descriptor, ordered by identifier.
pub fn longhands() -> &'static [UiPropertyDescriptor] {
    table::DESCRIPTORS
}

/// The descriptor `id` names, or `None` when no longhand carries it.
pub fn descriptor(id: UiPropertyId) -> Option<&'static UiPropertyDescriptor> {
    table::DESCRIPTORS
        .binary_search_by_key(&id.get(), |descriptor| descriptor.id.get())
        .ok()
        .map(|index| &table::DESCRIPTORS[index])
}

/// One property of an element, whichever half of the identifier space it
/// sits in: a longhand a stylesheet declares, or element state it does not.
#[derive(Clone, Copy)]
pub enum UiProperty {
    /// A canonical style longhand.
    Style(&'static UiPropertyDescriptor),
    /// A piece of element state.
    State(&'static UiStateProperty),
}

impl UiProperty {
    /// The property `id` names, or `None` when no property carries it.
    pub fn find(id: UiPropertyId) -> Option<Self> {
        descriptor(id)
            .map(Self::Style)
            .or_else(|| UiStateProperty::find(id).map(Self::State))
    }

    /// The property named `name`, or `None` when nothing is named that.
    pub fn named(name: &str) -> Option<Self> {
        descriptor_by_name(name).map(Self::Style).or_else(|| {
            acacia_ui_api::STATE_PROPERTIES
                .iter()
                .find(|row| row.name == name)
                .map(Self::State)
        })
    }

    /// The property's stable identifier.
    pub fn id(&self) -> UiPropertyId {
        match self {
            Self::Style(row) => row.id,
            Self::State(row) => row.id,
        }
    }

    /// The name an author spells the property by.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Style(row) => row.name,
            Self::State(row) => row.name,
        }
    }

    /// The value kinds the property takes.
    pub fn value_kinds(&self) -> &'static [UiPropertyValueKind] {
        match self {
            Self::Style(row) => row.kinds,
            Self::State(row) => row.kinds,
        }
    }

    /// What may be done with the property.
    pub fn access(&self) -> UiPropertyAccess {
        match self {
            Self::Style(row) => row.access(),
            Self::State(row) => row.access,
        }
    }
}

/// The descriptor for the longhand named `css_name`, or `None` when the name
/// is a shorthand or is not implemented.
pub fn descriptor_by_name(css_name: &str) -> Option<&'static UiPropertyDescriptor> {
    table::DESCRIPTORS.iter().find(|descriptor| descriptor.name == css_name)
}

/// ASCII case-insensitive lookup of a canonical longhand for CSS parsing.
pub(crate) fn descriptor_by_name_ascii_ci(css_name: &str) -> Option<&'static UiPropertyDescriptor> {
    table::DESCRIPTORS
        .iter()
        .find(|descriptor| descriptor.name.eq_ignore_ascii_case(css_name))
}

/// The descriptor of the longhand `declaration` sets.
pub fn descriptor_of(declaration: &CssProperty) -> &'static UiPropertyDescriptor {
    descriptor(declaration.id()).expect("every longhand declaration has a descriptor")
}

/// The stable identifier of the canonical longhand named `css_name`.
///
/// Shorthand and unknown names have no identifier.
pub fn longhand_id(css_name: &str) -> Option<UiPropertyId> {
    descriptor_by_name(css_name).map(UiPropertyDescriptor::id)
}

/// ASCII case-insensitive lookup of a canonical longhand ID for CSS parsing.
pub(crate) fn longhand_id_ascii_ci(css_name: &str) -> Option<UiPropertyId> {
    descriptor_by_name_ascii_ci(css_name).map(UiPropertyDescriptor::id)
}

/// The CSS name of the canonical longhand `id` identifies, or `None` when no
/// longhand carries that identifier.
pub fn longhand_css_name(id: UiPropertyId) -> Option<&'static str> {
    descriptor(id).map(UiPropertyDescriptor::name)
}

/// Whether `css_name` names a shorthand the parser expands into longhands.
///
/// A shorthand never reaches the cascade and never receives an identifier.
pub fn is_shorthand(css_name: &str) -> bool {
    crate::parser::shorthand::SHORTHANDS
        .iter()
        .any(|shorthand| shorthand.name == css_name)
}

/// Canonical lowercase CSS name of a shorthand, matched ASCII case-insensitively.
pub(crate) fn shorthand_canonical_name(css_name: &str) -> Option<&'static str> {
    crate::parser::shorthand::shorthand_canonical_name(css_name)
}

/// Every shorthand the parser expands into longhands.
pub fn shorthand_css_names() -> impl Iterator<Item = &'static str> {
    crate::parser::shorthand::SHORTHANDS
        .iter()
        .map(|shorthand| shorthand.name)
}

/// The longhands a shorthand writes, in the order the cascade applies them.
///
/// A name that is no shorthand writes nothing.
pub fn shorthand_longhands(css_name: &str) -> Vec<UiPropertyId> {
    if css_name == "all" {
        return all_shorthand_longhands();
    }
    crate::parser::shorthand::SHORTHANDS
        .iter()
        .find(|shorthand| shorthand.name == css_name)
        .map(|shorthand| resolve_shorthand_longhands(shorthand.longhands))
        .unwrap_or_default()
}

/// ASCII case-insensitive shorthand longhand resolution for CSS parsing.
pub(crate) fn shorthand_longhands_ascii_ci(css_name: &str) -> Vec<UiPropertyId> {
    if css_name.eq_ignore_ascii_case("all") {
        return all_shorthand_longhands();
    }
    crate::parser::shorthand::SHORTHANDS
        .iter()
        .find(|shorthand| shorthand.name.eq_ignore_ascii_case(css_name))
        .map(|shorthand| resolve_shorthand_longhands(shorthand.longhands))
        .unwrap_or_default()
}

fn all_shorthand_longhands() -> Vec<UiPropertyId> {
    longhands()
        .iter()
        .filter(|descriptor| !matches!(descriptor.name(), "direction" | "unicode-bidi"))
        .map(UiPropertyDescriptor::id)
        .collect()
}

fn resolve_shorthand_longhands(names: &[&str]) -> Vec<UiPropertyId> {
    names
        .iter()
        .map(|name| longhand_id(name).expect("a shorthand writes canonical longhands"))
        .collect()
}

// ---------------------------------------------------------------------------
// Services
// ---------------------------------------------------------------------------

/// Apply one canonical longhand declaration to a computed style.
///
/// Shorthands are expanded during parsing, so the cascade only ever sees
/// longhands and every declaration writes exactly the fields its own
/// identifier names.
pub fn apply(style: &mut ComputedStyle, declaration: &CssProperty) {
    descriptor_of(declaration).apply(style, declaration);
}

/// Initial values with only the inheriting longhands copied from `parent`.
pub fn inherited_from(parent: &ComputedStyle) -> ComputedStyle {
    let mut style = ComputedStyle::default();
    for descriptor in longhands() {
        descriptor.inherit(&mut style, parent);
    }
    // Custom properties inherit as one environment rather than a row at a
    // time, and the child shares its parent's until it declares one itself.
    style.custom_properties = parent.custom_properties.clone();
    // The root's font size is settled for the whole document: `rem` is worth
    // the same on every element under it, however deep.
    style.root_font_size = parent.root_font_size;
    style.language = parent.language.clone();
    style.text_align = style.text_align_spec.resolve(style.direction);
    style
}

/// Everything that must be redone because `new` differs from `old`.
pub fn damage_between(old: &ComputedStyle, new: &ComputedStyle) -> UiDamage {
    let mut damage = UiDamage::NONE;
    for descriptor in longhands() {
        if descriptor.changed(old, new) {
            damage |= descriptor.damage;
        }
    }
    if old.material_properties != new.material_properties {
        damage |= UiDamage::PAINT;
    }
    // The language decides how text is prepared, so it changes the glyphs
    // shaped and the width every line reports, as `text-transform` does.
    if old.language != new.language {
        damage |= UiDamage::LAYOUT | UiDamage::PAINT;
    }
    damage
}

#[cfg(test)]
#[path = "../tests/property/registry/ids.rs"]
mod id_tests;

#[cfg(test)]
#[path = "../tests/property/registry/descriptors.rs"]
mod descriptor_tests;

#[cfg(test)]
#[path = "../tests/property/registry/keywords.rs"]
mod keyword_tests;

#[cfg(test)]
#[path = "../tests/property/registry/wire.rs"]
mod wire_tests;

#[cfg(test)]
#[path = "../tests/property/registry/space.rs"]
mod space_tests;

#[cfg(test)]
#[path = "../tests/property/registry/read.rs"]
mod read_tests;

#[cfg(test)]
#[path = "../tests/property/registry/format.rs"]
mod format_tests;

#[cfg(test)]
#[path = "../tests/property/registry/in_place.rs"]
mod in_place_tests;
