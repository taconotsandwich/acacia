//! The property registry: one descriptor per canonical longhand.
//!
//! Every fact about a longhand is written down exactly once, in one row of
//! [`table`]: its stable identifier, its CSS name, the grammar that parses its
//! value, the canonical [`UiStyleValueKind`]s that value takes, its initial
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
//! reserved ranges by concern, each with spare numbers:
//!
//! | range     | concern            | range     | concern              |
//! |-----------|--------------------|-----------|----------------------|
//! | 1-19      | box and stacking   | 110-119   | border width         |
//! | 20-39     | flex               | 120-129   | border color         |
//! | 40-59     | grid               | 130-139   | border radius        |
//! | 60-79     | sizing             | 140-149   | border image         |
//! | 80-89     | inset              | 150-169   | background           |
//! | 90-99     | margin             | 170-189   | text and font        |
//! | 100-109   | padding            | 190-209   | effects and animation|
//! |           |                    | 210-229   | image presentation   |
//!
//! Shorthands are absent on purpose. A shorthand is expanded into longhands
//! before the cascade sees it, so it has no identifier and can never be a
//! runtime mutation target. Some CSS shorthands are single longhands here
//! because the engine stores exactly one computed value for them: `overflow`
//! and `transition` have no per-axis or per-part longhands.

use acacia_ui_api::{UiPropertyId, UiStyleValueKind};
use cssparser::Parser;

use crate::animation::AnimatableValue;
use crate::computed::ComputedStyle;
use crate::property::CssProperty;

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
    /// A unitless number is blended.
    Number,
    /// A pixel length is blended. Values with no pixel form for the current
    /// frame (`auto`, a percentage) do not start a transition.
    Length,
    /// RGBA channels are blended.
    Color,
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
    pub const FONT_WEIGHT: UiEditorControl = UiEditorControl::Number {
        min: 1.0,
        max: 1000.0,
    };
}

/// One longhand's value grammar.
pub struct UiGrammar {
    /// Parses this longhand's value into the canonical typed declaration.
    parse: for<'i, 't> fn(&mut Parser<'i, 't>) -> Result<CssProperty, ()>,
    /// The closed keyword set this grammar accepts, in declaration order, or
    /// empty when the grammar is not a keyword set.
    keywords: &'static [&'static str],
}

impl UiGrammar {
    /// A grammar that is not a closed keyword set.
    pub const fn new(
        parse: for<'i, 't> fn(&mut Parser<'i, 't>) -> Result<CssProperty, ()>,
    ) -> Self {
        Self {
            parse,
            keywords: &[],
        }
    }
}

/// How one longhand interpolates, and how a transition reads and writes it.
pub struct UiAnimation {
    kind: UiInterpolation,
    read: fn(&ComputedStyle) -> Option<AnimatableValue>,
    write: fn(&mut ComputedStyle, &AnimatableValue),
}

/// Everything the engine knows about one canonical longhand.
pub struct UiPropertyDescriptor {
    id: UiPropertyId,
    name: &'static str,
    grammar: UiGrammar,
    initial: &'static str,
    kinds: &'static [UiStyleValueKind],
    editor: UiEditorControl,
    damage: UiDamage,
    inherit: Option<fn(&mut ComputedStyle, &ComputedStyle)>,
    animation: Option<UiAnimation>,
    apply: fn(&mut ComputedStyle, &CssProperty),
    changed: fn(&ComputedStyle, &ComputedStyle) -> bool,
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
    pub fn parse<'i, 't>(&self, input: &mut Parser<'i, 't>) -> Result<CssProperty, ()> {
        (self.grammar.parse)(input)
    }

    /// Parse a complete authored value, rejecting trailing junk.
    pub fn parse_value(&self, value: &str) -> Result<CssProperty, ()> {
        let mut input = cssparser::ParserInput::new(value);
        let mut parser = Parser::new(&mut input);
        let parsed = self.parse(&mut parser)?;
        parser.expect_exhausted().map_err(|_| ())?;
        Ok(parsed)
    }

    /// The keywords this longhand accepts, in declaration order. Empty when
    /// its grammar is not a closed keyword set.
    pub fn keywords(&self) -> &'static [&'static str] {
        self.grammar.keywords
    }

    /// This longhand's initial value, in the syntax its own grammar accepts.
    pub fn initial(&self) -> &'static str {
        self.initial
    }

    /// The canonical typed payloads this longhand's value takes.
    ///
    /// Empty for the few longhands whose computed value has no
    /// [`UiStyleValueKind`] yet; those are pinned by test so the set can only
    /// shrink.
    pub fn value_kinds(&self) -> &'static [UiStyleValueKind] {
        self.kinds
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
    pub fn animatable_value(&self, style: &ComputedStyle) -> Option<AnimatableValue> {
        (self.animation.as_ref()?.read)(style)
    }

    /// Write an interpolated value back onto a computed style.
    pub fn set_animatable_value(&self, style: &mut ComputedStyle, value: &AnimatableValue) {
        if let Some(animation) = &self.animation {
            (animation.write)(style, value);
        }
    }
}

// ---------------------------------------------------------------------------
// Row expansion
// ---------------------------------------------------------------------------

/// A grammar that accepts a closed keyword set, listed once: the same list is
/// what the parser matches, what the editor offers, and what the manifest
/// publishes.
macro_rules! keywords {
    ($wrap:path { $($css:literal => $value:expr),+ $(,)? }) => {
        $crate::property::registry::UiGrammar {
            parse: |input| {
                let ident = input.expect_ident().map_err(|_| ())?;
                match ident.as_ref() {
                    $($css => Ok($wrap($value)),)+
                    _ => Err(()),
                }
            },
            keywords: &[$($css),+],
        }
    };
    ({ $($css:literal => $value:expr),+ $(,)? }) => {
        $crate::property::registry::UiGrammar {
            parse: |input| {
                let ident = input.expect_ident().map_err(|_| ())?;
                match ident.as_ref() {
                    $($css => Ok($value),)+
                    _ => Err(()),
                }
            },
            keywords: &[$($css),+],
        }
    };
}

/// A grammar parsed by `$parse`, whose result becomes `$wrap`'s declaration.
///
/// The `values` form states the closed set of authored spellings the grammar
/// accepts where that set is not one identifier per value (`row dense`). The
/// list is published exactly like a [`keywords!`] one, so such a property still
/// edits as a choice instead of free text.
macro_rules! grammar {
    ($parse:path => $wrap:path) => {
        $crate::property::registry::UiGrammar::new(|input| $parse(input).map($wrap))
    };
    ($parse:path => $wrap:path, values [$($css:literal),+ $(,)?]) => {
        $crate::property::registry::UiGrammar {
            parse: |input| $parse(input).map($wrap),
            keywords: &[$($css),+],
        }
    };
}

/// The write half of a row: assign the declaration's payload to its field,
/// unless the row states how to write it.
macro_rules! apply_fn {
    ([$variant:ident, $($field:ident).+]) => {
        |style, declaration| {
            if let $crate::property::CssProperty::$variant(value) = declaration {
                style.$($field).+ = ::core::clone::Clone::clone(value);
            }
        }
    };
    ([$variant:ident, $($field:ident).+] $custom:expr) => {
        $custom
    };
}

/// The change half of a row: compare the field the row names, unless the row
/// states how to compare it.
macro_rules! changed_fn {
    ([$($field:ident).+]) => {
        |old: &$crate::computed::ComputedStyle, new: &$crate::computed::ComputedStyle| {
            old.$($field).+ != new.$($field).+
        }
    };
    ([$($field:ident).+] $custom:expr) => {
        $custom
    };
}

/// The inheritance half of a row: absent unless the row says `inherit yes`.
macro_rules! inherit_fn {
    ([$($field:ident).+]) => {
        None
    };
    ([$($field:ident).+] yes) => {
        Some(
            (|child: &mut $crate::computed::ComputedStyle,
              parent: &$crate::computed::ComputedStyle| {
                child.$($field).+ = ::core::clone::Clone::clone(&parent.$($field).+);
            }) as fn(&mut $crate::computed::ComputedStyle, &$crate::computed::ComputedStyle),
        )
    };
}

/// The interpolation half of a row: absent unless the row names an
/// interpolation kind, in which case the row's own field is what moves.
macro_rules! animation_fn {
    ([$($field:ident).+]) => {
        None
    };
    ([$($field:ident).+] $kind:tt) => {
        Some($crate::property::registry::UiAnimation {
            kind: $crate::property::registry::UiInterpolation::$kind,
            read: |style: &$crate::computed::ComputedStyle| {
                $crate::animation::Animatable::to_animatable(style.$($field).+)
            },
            write: |style: &mut $crate::computed::ComputedStyle, value| {
                style.$($field).+ =
                    $crate::animation::Animatable::from_animatable(style.$($field).+, value);
            },
        })
    };
}

/// The canonical longhand table.
///
/// One row per longhand, one longhand per row: the row is the only place its
/// identifier, grammar, initial value, inheritance, damage, interpolation, and
/// editor control are written down. A row reads
///
/// ```text
/// <id>, "<css name>", <CssProperty variant> -> <ComputedStyle field>,
///     grammar <grammar>,
///     initial "<initial value>",
///     [inherit yes,] [animate <kind>,] [apply <fn>,] [changed <fn>,]
///     kinds [<UiStyleValueKind>...], editor <control>, damage <flags>;
/// ```
///
/// The field the row names is what inheritance copies, what interpolation
/// moves, what a declaration writes, and what a restyle compares; a row states
/// `apply` or `changed` only where the value is not one plain field.
///
/// The rows themselves live one module per reserved identifier range, so this
/// is invoked with the list of those groups rather than with the rows:
///
/// ```text
/// properties! { [rows_flex, rows_grid, ...] }
/// ```
///
/// Each group is a macro of the shape
///
/// ```text
/// macro_rules! rows_flex {
///     ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
///         $cb! { [$($rest),*] $($rows)* <its own rows> }
///     };
/// }
/// ```
///
/// so the groups are asked for their rows one after another, each appending to
/// what the ones before it gathered. Only when the list runs out are the rows
/// expanded, as one array and one match: splitting the rows across files
/// therefore costs neither the identifier order nor the compile-time
/// exhaustiveness of `CssProperty::id`.
macro_rules! properties {
    // Hand the rows gathered so far to the next group, which appends its own.
    ([$head:ident $(, $tail:ident)* $(,)?] $($rows:tt)*) => {
        $head! { properties [$($tail),*] $($rows)* }
    };

    // Every group has spoken: expand what they gathered.
    ([] $($rows:tt)*) => {
        properties! { @table $($rows)* }
    };

    (@table $(
        $id:literal, $css:literal, $variant:ident -> $($field:ident).+,
            grammar $grammar:expr,
            initial $initial:literal,
            $(inherit $inherit:tt,)?
            $(animate $animate:tt,)?
            $(apply $apply:expr,)?
            $(changed $changed:expr,)?
            kinds [ $($kind:ident),* ],
            editor $editor:expr,
            damage $($damage:ident)|+ ;
    )*) => {
        /// Every canonical longhand, ordered by identifier.
        pub(crate) static DESCRIPTORS: &[UiPropertyDescriptor] = &[
            $(UiPropertyDescriptor {
                id: ::acacia_ui_api::UiPropertyId::new($id),
                name: $css,
                grammar: $grammar,
                initial: $initial,
                kinds: &[$(::acacia_ui_api::UiStyleValueKind::$kind),*],
                editor: $editor,
                damage: $crate::property::registry::UiDamage::from_bits_truncate(
                    $($crate::property::registry::UiDamage::$damage.bits())|+
                ),
                inherit: inherit_fn!([$($field).+] $($inherit)?),
                animation: animation_fn!([$($field).+] $($animate)?),
                apply: apply_fn!([$variant, $($field).+] $($apply)?),
                changed: changed_fn!([$($field).+] $($changed)?),
            },)*
        ];

        impl $crate::property::CssProperty {
            /// The stable identifier of this longhand.
            ///
            /// Every parsed declaration is a longhand, so every declaration
            /// has an identifier.
            pub fn id(&self) -> ::acacia_ui_api::UiPropertyId {
                match self {
                    $(Self::$variant { .. } => ::acacia_ui_api::UiPropertyId::new($id),)*
                }
            }
        }
    };
}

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

/// The descriptor for the longhand named `css_name`, or `None` when the name
/// is a shorthand or is not implemented.
pub fn descriptor_by_name(css_name: &str) -> Option<&'static UiPropertyDescriptor> {
    table::DESCRIPTORS
        .iter()
        .find(|descriptor| descriptor.name == css_name)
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

/// The CSS name of the canonical longhand `id` identifies, or `None` when no
/// longhand carries that identifier.
pub fn longhand_css_name(id: UiPropertyId) -> Option<&'static str> {
    descriptor(id).map(UiPropertyDescriptor::name)
}

/// Whether `css_name` names a shorthand the parser expands into longhands.
///
/// A shorthand never reaches the cascade and never receives an identifier.
pub fn is_shorthand(css_name: &str) -> bool {
    crate::parser::shorthand::shorthand_expander(css_name).is_some()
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
    crate::parser::shorthand::SHORTHANDS
        .iter()
        .find(|shorthand| shorthand.name == css_name)
        .map(|shorthand| {
            shorthand
                .longhands
                .iter()
                .map(|name| longhand_id(name).expect("a shorthand writes canonical longhands"))
                .collect()
        })
        .unwrap_or_default()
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
    damage
}

#[cfg(test)]
#[path = "../tests/property/registry/ids.rs"]
mod id_tests;

#[cfg(test)]
#[path = "../tests/property/registry/descriptors.rs"]
mod descriptor_tests;
