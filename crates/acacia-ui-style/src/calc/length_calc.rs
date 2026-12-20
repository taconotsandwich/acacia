//! Interned mixed length-percentage `calc()` expressions, and the
//! `anchor()` references an inset property may hold in them.

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Opaque, `Copy`, `Send + Sync` handle to a mixed length-percentage AST in the
/// global interner.
///
/// Serializes as the underlying [`LengthCalc`] tree and re-interns on
/// deserialize so compiled stylesheets remain portable across processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalcId(NonZeroU32);

/// The edge of its anchor's border box an `anchor()` measures (CSS Anchor
/// Positioning 1 § 3.2.1), along the axis of the inset property it is in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum AnchorSide {
    /// The edge on the same side as the inset property.
    Inside,
    /// The edge on the side opposite the inset property.
    Outside,
    /// The top edge, read in `top` and `bottom` only.
    Top,
    /// The right edge, read in `left` and `right` only.
    Right,
    /// The bottom edge, read in `top` and `bottom` only.
    Bottom,
    /// The left edge, read in `left` and `right` only.
    Left,
    /// The start edge in the containing block's writing direction.
    Start,
    /// The end edge in the containing block's writing direction.
    End,
    /// The start edge in the positioned box's own writing direction.
    SelfStart,
    /// The end edge in the positioned box's own writing direction.
    SelfEnd,
    /// Halfway from the start edge to the end edge.
    Center,
    /// That percentage of the way from the start edge to the end edge, in
    /// the containing block's writing direction.
    Percent(f32),
}

/// Every side written as a keyword, with its keyword.
const KEYWORD_SIDES: [(AnchorSide, &str); 11] = [
    (AnchorSide::Inside, "inside"),
    (AnchorSide::Outside, "outside"),
    (AnchorSide::Top, "top"),
    (AnchorSide::Right, "right"),
    (AnchorSide::Bottom, "bottom"),
    (AnchorSide::Left, "left"),
    (AnchorSide::Start, "start"),
    (AnchorSide::End, "end"),
    (AnchorSide::SelfStart, "self-start"),
    (AnchorSide::SelfEnd, "self-end"),
    (AnchorSide::Center, "center"),
];

impl AnchorSide {
    /// The side `keyword` names, ASCII case insensitively.
    pub(crate) fn named(keyword: &str) -> Option<Self> {
        KEYWORD_SIDES
            .iter()
            .find(|(_, word)| word.eq_ignore_ascii_case(keyword))
            .map(|(side, _)| *side)
    }

    /// Where this side sits in [`KEYWORD_SIDES`], or `None` for a percentage.
    fn keyword_position(self) -> Option<usize> {
        KEYWORD_SIDES.iter().position(|(side, _)| *side == self)
    }

    fn format(self) -> String {
        match (self, self.keyword_position()) {
            (Self::Percent(pct), _) => format!("{}%", fmt_num(pct)),
            (_, Some(position)) => KEYWORD_SIDES[position].1.to_string(),
            (_, None) => String::new(),
        }
    }

    /// The interner key of this side: a percentage's bits, or a keyword's
    /// position past every one of them.
    fn key(self) -> u64 {
        match self {
            Self::Percent(pct) => u64::from(norm_bits(pct)),
            side => (1 << 32) + side.keyword_position().map_or(0, |position| position as u64),
        }
    }
}

/// The dimension of its anchor's border box an `anchor-size()` measures
/// (CSS Anchor Positioning 1 § 3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnchorSize {
    Width,
    Height,
    Block,
    Inline,
    SelfBlock,
    SelfInline,
}

const KEYWORD_SIZES: [(AnchorSize, &str); 6] = [
    (AnchorSize::Width, "width"),
    (AnchorSize::Height, "height"),
    (AnchorSize::Block, "block"),
    (AnchorSize::Inline, "inline"),
    (AnchorSize::SelfBlock, "self-block"),
    (AnchorSize::SelfInline, "self-inline"),
];

impl AnchorSize {
    pub(crate) fn named(keyword: &str) -> Option<Self> {
        KEYWORD_SIZES
            .iter()
            .find(|(_, word)| word.eq_ignore_ascii_case(keyword))
            .map(|(size, _)| *size)
    }

    fn keyword_position(self) -> usize {
        KEYWORD_SIZES
            .iter()
            .position(|(size, _)| *size == self)
            .unwrap_or(0)
    }

    fn format(self) -> &'static str {
        KEYWORD_SIZES[self.keyword_position()].1
    }
}

/// Unevaluated length-percentage arithmetic tree retained when pixels and
/// percentages cannot fold until layout supplies a percentage basis, or until
/// layout places the anchor an `anchor()` in it measures.
///
/// Each node computes a magnitude: a length in pixels, a percentage as the
/// pixels it takes of the basis, an angle in degrees, a time in seconds, and
/// a product or quotient as the product or quotient of its operands'. The
/// tree as a whole is a length; its subtrees may be of any type the
/// expression's arithmetic passed through, such as `50% * 2px` in
/// `calc(50% * 2px / 1px)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LengthCalc {
    Px(f32),
    Percent(f32),
    Sum(Box<LengthCalc>, Box<LengthCalc>),
    Difference(Box<LengthCalc>, Box<LengthCalc>),
    Scale(Box<LengthCalc>, f32),
    Divide(Box<LengthCalc>, f32),
    Min(Box<LengthCalc>, Box<LengthCalc>),
    Max(Box<LengthCalc>, Box<LengthCalc>),
    Clamp {
        min: Box<LengthCalc>,
        val: Box<LengthCalc>,
        max: Box<LengthCalc>,
    },
    /// A plain number.
    Number(f32),
    /// An angle in degrees.
    Deg(f32),
    /// A time in seconds.
    Seconds(f32),
    /// A product whose operands are both more than a plain number.
    Product(Box<LengthCalc>, Box<LengthCalc>),
    /// A quotient whose divisor is more than a plain number.
    Quotient(Box<LengthCalc>, Box<LengthCalc>),
    /// `anchor()`: the inset that puts the positioned box's edge on `side`
    /// of its anchor, or `fallback` where it has no anchor to measure.
    Anchor {
        /// The anchor name it asks for, or `None` for the box's default
        /// anchor.
        name: Option<String>,
        /// The edge of the anchor it measures.
        side: AnchorSide,
        /// What it is where it measures nothing; without one the whole
        /// declaration is invalid at computed-value time.
        fallback: Option<Box<LengthCalc>>,
    },
    /// `anchor-size()`: the width or height of its anchor's border box, or
    /// `fallback` where it has no anchor to measure.
    AnchorSize {
        /// The anchor name it asks for, or `None` for the box's default
        /// anchor.
        name: Option<String>,
        /// The anchor dimension it measures, or `None` to match the axis of
        /// the property holding it.
        size: Option<AnchorSize>,
        /// What it is where it measures nothing; without one the whole
        /// declaration is invalid at computed-value time.
        fallback: Option<Box<LengthCalc>>,
    },
}

impl LengthCalc {
    /// Evaluate against `basis` (the percentage reference length in pixels).
    /// A result that is not a finite number is zero.
    pub fn evaluate(&self, basis: f32) -> f32 {
        let raw = self.magnitude(basis);
        if raw.is_finite() { raw } else { 0.0 }
    }

    /// The magnitude this node computes against `basis`, finite or not. An
    /// `anchor()` or `anchor-size()` measures nothing here, so it is its
    /// fallback.
    pub(crate) fn magnitude(&self, basis: f32) -> f32 {
        self.measure(basis, &mut |_, _| None, &mut |_, _| None)
            .unwrap_or(f32::NAN)
    }

    /// The magnitude this node computes against `basis` with each `anchor()`
    /// and `anchor-size()` in it measured by the given callbacks, or `None`
    /// when one measures nothing and has no fallback.
    fn measure(
        &self,
        basis: f32,
        anchor: &mut dyn FnMut(Option<&str>, AnchorSide) -> Option<f32>,
        anchor_size: &mut dyn FnMut(Option<&str>, Option<AnchorSize>) -> Option<f32>,
    ) -> Option<f32> {
        Some(match self {
            Self::Px(value) | Self::Number(value) | Self::Deg(value) | Self::Seconds(value) => *value,
            Self::Percent(pct) => basis * pct / 100.0,
            Self::Sum(a, b) => a.measure(basis, anchor, anchor_size)? + b.measure(basis, anchor, anchor_size)?,
            Self::Difference(a, b) => a.measure(basis, anchor, anchor_size)? - b.measure(basis, anchor, anchor_size)?,
            Self::Scale(a, factor) => a.measure(basis, anchor, anchor_size)? * *factor,
            Self::Divide(a, divisor) => a.measure(basis, anchor, anchor_size)? / *divisor,
            Self::Product(a, b) => a.measure(basis, anchor, anchor_size)? * b.measure(basis, anchor, anchor_size)?,
            Self::Quotient(a, b) => a.measure(basis, anchor, anchor_size)? / b.measure(basis, anchor, anchor_size)?,
            Self::Min(a, b) => a
                .measure(basis, anchor, anchor_size)?
                .min(b.measure(basis, anchor, anchor_size)?),
            Self::Max(a, b) => a
                .measure(basis, anchor, anchor_size)?
                .max(b.measure(basis, anchor, anchor_size)?),
            Self::Clamp { min, val, max } => {
                let lo = min.measure(basis, anchor, anchor_size)?;
                let hi = max.measure(basis, anchor, anchor_size)?;
                val.measure(basis, anchor, anchor_size)?.min(hi).max(lo)
            }
            Self::Anchor { name, side, fallback } => match anchor(name.as_deref(), *side) {
                Some(length) => length,
                None => fallback.as_deref()?.measure(basis, anchor, anchor_size)?,
            },
            Self::AnchorSize { name, size, fallback } => match anchor_size(name.as_deref(), *size) {
                Some(length) => length,
                None => fallback.as_deref()?.measure(basis, anchor, anchor_size)?,
            },
        })
    }

    /// Whether an `anchor()` or `anchor-size()` appears anywhere in this tree.
    pub(crate) fn reads_anchor(&self) -> bool {
        match self {
            Self::Anchor { .. } | Self::AnchorSize { .. } => true,
            Self::Px(_) | Self::Percent(_) | Self::Number(_) | Self::Deg(_) | Self::Seconds(_) => false,
            Self::Scale(a, _) | Self::Divide(a, _) => a.reads_anchor(),
            Self::Sum(a, b)
            | Self::Difference(a, b)
            | Self::Product(a, b)
            | Self::Quotient(a, b)
            | Self::Min(a, b)
            | Self::Max(a, b) => a.reads_anchor() || b.reads_anchor(),
            Self::Clamp { min, val, max } => min.reads_anchor() || val.reads_anchor() || max.reads_anchor(),
        }
    }

    /// Whether a percentage, `anchor()`, or `anchor-size()` is anywhere in this
    /// tree, so its magnitude waits for layout.
    pub(crate) fn waits_for_layout(&self) -> bool {
        match self {
            Self::Percent(_) | Self::Anchor { .. } | Self::AnchorSize { .. } => true,
            Self::Px(_) | Self::Number(_) | Self::Deg(_) | Self::Seconds(_) => false,
            Self::Scale(a, _) | Self::Divide(a, _) => a.waits_for_layout(),
            Self::Sum(a, b)
            | Self::Difference(a, b)
            | Self::Product(a, b)
            | Self::Quotient(a, b)
            | Self::Min(a, b)
            | Self::Max(a, b) => a.waits_for_layout() || b.waits_for_layout(),
            Self::Clamp { min, val, max } => min.waits_for_layout() || val.waits_for_layout() || max.waits_for_layout(),
        }
    }

    fn key(&self) -> CalcKey {
        match self {
            Self::Px(v) => CalcKey::Px(norm_bits(*v)),
            Self::Percent(v) => CalcKey::Percent(norm_bits(*v)),
            Self::Sum(a, b) => CalcKey::Sum(Box::new(a.key()), Box::new(b.key())),
            Self::Difference(a, b) => CalcKey::Difference(Box::new(a.key()), Box::new(b.key())),
            Self::Scale(a, f) => CalcKey::Scale(Box::new(a.key()), norm_bits(*f)),
            Self::Divide(a, d) => CalcKey::Divide(Box::new(a.key()), norm_bits(*d)),
            Self::Min(a, b) => CalcKey::Min(Box::new(a.key()), Box::new(b.key())),
            Self::Max(a, b) => CalcKey::Max(Box::new(a.key()), Box::new(b.key())),
            Self::Clamp { min, val, max } => CalcKey::Clamp {
                min: Box::new(min.key()),
                val: Box::new(val.key()),
                max: Box::new(max.key()),
            },
            Self::Number(v) => CalcKey::Number(norm_bits(*v)),
            Self::Deg(v) => CalcKey::Deg(norm_bits(*v)),
            Self::Seconds(v) => CalcKey::Seconds(norm_bits(*v)),
            Self::Product(a, b) => CalcKey::Product(Box::new(a.key()), Box::new(b.key())),
            Self::Quotient(a, b) => CalcKey::Quotient(Box::new(a.key()), Box::new(b.key())),
            Self::Anchor { name, side, fallback } => CalcKey::Anchor {
                name: name.clone(),
                side: side.key(),
                fallback: fallback.as_ref().map(|fallback| Box::new(fallback.key())),
            },
            Self::AnchorSize { name, size, fallback } => CalcKey::AnchorSize {
                name: name.clone(),
                size: *size,
                fallback: fallback.as_ref().map(|fallback| Box::new(fallback.key())),
            },
        }
    }

    fn format_top_level(&self) -> String {
        match self {
            Self::Min(a, b) => format!("min({}, {})", a.format_inner(false), b.format_inner(false)),
            Self::Max(a, b) => format!("max({}, {})", a.format_inner(false), b.format_inner(false)),
            Self::Clamp { min, val, max } => format!(
                "clamp({}, {}, {})",
                min.format_inner(false),
                val.format_inner(false),
                max.format_inner(false)
            ),
            Self::Anchor { .. } | Self::AnchorSize { .. } => self.format_inner(false),
            _ => format!("calc({})", self.format_inner(false)),
        }
    }

    fn format_inner(&self, wrap_additive: bool) -> String {
        match self {
            Self::Px(px) => format!("{}px", fmt_num(*px)),
            Self::Percent(pct) => format!("{}%", fmt_num(*pct)),
            Self::Number(number) => fmt_num(*number),
            Self::Deg(deg) => format!("{}deg", fmt_num(*deg)),
            Self::Seconds(seconds) => format!("{}s", fmt_num(*seconds)),
            Self::Sum(a, b) => {
                let s = format!("{} + {}", a.format_inner(false), b.format_inner(false));
                if wrap_additive { format!("({s})") } else { s }
            }
            Self::Difference(a, b) => {
                let b_needs_parens = matches!(**b, Self::Sum(_, _) | Self::Difference(_, _));
                let s = format!("{} - {}", a.format_inner(false), b.format_inner(b_needs_parens));
                if wrap_additive { format!("({s})") } else { s }
            }
            Self::Scale(a, factor) => format!("{} * {}", a.format_inner(true), fmt_num(*factor)),
            Self::Divide(a, divisor) => format!("{} / {}", a.format_inner(true), fmt_num(*divisor)),
            Self::Product(a, b) => format!("{} * {}", a.format_inner(true), b.format_inner(true)),
            // A divisor that is itself a product or quotient is one operand
            // only inside parentheses: `a / (b * c)` is not `a / b * c`.
            Self::Quotient(a, b) => {
                let divisor = if matches!(
                    **b,
                    Self::Scale(..) | Self::Divide(..) | Self::Product(..) | Self::Quotient(..)
                ) {
                    format!("({})", b.format_inner(false))
                } else {
                    b.format_inner(true)
                };
                format!("{} / {}", a.format_inner(true), divisor)
            }
            Self::Min(a, b) => format!("min({}, {})", a.format_inner(false), b.format_inner(false)),
            Self::Max(a, b) => format!("max({}, {})", a.format_inner(false), b.format_inner(false)),
            Self::Clamp { min, val, max } => format!(
                "clamp({}, {}, {})",
                min.format_inner(false),
                val.format_inner(false),
                max.format_inner(false)
            ),
            Self::Anchor { name, side, fallback } => {
                let mut css = String::from("anchor(");
                if let Some(name) = name {
                    css.push_str(name);
                    css.push(' ');
                }
                css.push_str(&side.format());
                if let Some(fallback) = fallback {
                    css.push_str(", ");
                    // A fallback is one `<length-percentage>`: arithmetic
                    // there is written as a math function of its own.
                    match **fallback {
                        Self::Px(_) | Self::Percent(_) => css.push_str(&fallback.format_inner(false)),
                        _ => css.push_str(&fallback.format_top_level()),
                    }
                }
                css.push(')');
                css
            }
            Self::AnchorSize { name, size, fallback } => {
                let mut css = String::from("anchor-size(");
                if let Some(name) = name {
                    css.push_str(name);
                    if size.is_some() {
                        css.push(' ');
                    }
                }
                if let Some(size) = size {
                    css.push_str(size.format());
                }
                if let Some(fallback) = fallback {
                    if name.is_some() || size.is_some() {
                        css.push_str(", ");
                    }
                    match **fallback {
                        Self::Px(_) | Self::Percent(_) => css.push_str(&fallback.format_inner(false)),
                        _ => css.push_str(&fallback.format_top_level()),
                    }
                }
                css.push(')');
                css
            }
        }
    }
}

fn fmt_num(value: f32) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let rounded = value.round();
    if (value - rounded).abs() == 0.0 && rounded.abs() < 1.0e9 {
        return format!("{}", rounded as i64);
    }
    format!("{value}")
}

fn norm_bits(v: f32) -> u32 {
    if v == 0.0 { 0 } else { v.to_bits() }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum CalcKey {
    Px(u32),
    Percent(u32),
    Sum(Box<CalcKey>, Box<CalcKey>),
    Difference(Box<CalcKey>, Box<CalcKey>),
    Scale(Box<CalcKey>, u32),
    Divide(Box<CalcKey>, u32),
    Min(Box<CalcKey>, Box<CalcKey>),
    Max(Box<CalcKey>, Box<CalcKey>),
    Clamp {
        min: Box<CalcKey>,
        val: Box<CalcKey>,
        max: Box<CalcKey>,
    },
    Number(u32),
    Deg(u32),
    Seconds(u32),
    Product(Box<CalcKey>, Box<CalcKey>),
    Quotient(Box<CalcKey>, Box<CalcKey>),
    Anchor {
        name: Option<String>,
        side: u64,
        fallback: Option<Box<CalcKey>>,
    },
    AnchorSize {
        name: Option<String>,
        size: Option<AnchorSize>,
        fallback: Option<Box<CalcKey>>,
    },
}

#[derive(Default)]
struct CalcInterner {
    items: Vec<LengthCalc>,
    by_key: HashMap<CalcKey, CalcId>,
}

static INTERNER: LazyLock<RwLock<CalcInterner>> = LazyLock::new(|| RwLock::new(CalcInterner::default()));

/// Intern `expr`, returning its deduplicated [`CalcId`].
pub(crate) fn intern_calc(expr: LengthCalc) -> CalcId {
    let key = expr.key();
    if let Ok(guard) = INTERNER.read()
        && let Some(&id) = guard.by_key.get(&key)
    {
        return id;
    }
    let mut guard = INTERNER.write().expect("calc interner lock poisoned");
    if let Some(&id) = guard.by_key.get(&key) {
        return id;
    }
    let index = guard.items.len() + 1;
    let raw = u32::try_from(index).expect("calc interner capacity exceeded");
    let id = CalcId(NonZeroU32::new(raw).expect("1-based non-zero index"));
    guard.items.push(expr);
    guard.by_key.insert(key, id);
    id
}

impl CalcId {
    /// Evaluate this expression against `basis` (pixels).
    pub fn evaluate(self, basis: f32) -> f32 {
        let guard = INTERNER.read().expect("calc interner lock poisoned");
        let index = (self.0.get() - 1) as usize;
        guard.items.get(index).map_or(0.0, |expr| expr.evaluate(basis))
    }

    /// Whether this expression contains an `anchor()` or `anchor-size()` call.
    pub fn reads_anchor(self) -> bool {
        let guard = INTERNER.read().expect("calc interner lock poisoned");
        let index = (self.0.get() - 1) as usize;
        guard.items.get(index).is_some_and(LengthCalc::reads_anchor)
    }

    /// Evaluate this expression against `basis` (pixels), with each
    /// `anchor()` in it measured by `anchor` and each `anchor-size()` measured
    /// by `anchor_size`.
    pub fn evaluate_anchored_with(
        self,
        basis: f32,
        anchor: &mut dyn FnMut(Option<&str>, AnchorSide) -> Option<f32>,
        anchor_size: &mut dyn FnMut(Option<&str>, Option<AnchorSize>) -> Option<f32>,
    ) -> Option<f32> {
        let expr = {
            let guard = INTERNER.read().expect("calc interner lock poisoned");
            let index = (self.0.get() - 1) as usize;
            guard.items.get(index)?.clone()
        };
        let raw = expr.measure(basis, anchor, anchor_size)?;
        Some(if raw.is_finite() { raw } else { 0.0 })
    }

    /// Evaluate this inset expression against `basis` (pixels), with each
    /// `anchor()` in it measured by `anchor`: given the anchor name it asks
    /// for (`None` for the default anchor) and the side it measures, the
    /// inset in pixels, or `None` when it has no anchor to measure.
    ///
    /// `None` is a declaration invalid at computed-value time: an `anchor()`
    /// measured nothing and had no fallback (CSS Anchor Positioning 1
    /// § 3.2.1). A result that is not a finite number is zero, as in
    /// [`Self::evaluate`].
    pub fn evaluate_anchored(
        self,
        basis: f32,
        anchor: &mut dyn FnMut(Option<&str>, AnchorSide) -> Option<f32>,
    ) -> Option<f32> {
        self.evaluate_anchored_with(basis, anchor, &mut |_, _| None)
    }

    /// Snapshot the underlying AST expression.
    pub fn expression(self) -> LengthCalc {
        let guard = INTERNER.read().expect("calc interner lock poisoned");
        let index = (self.0.get() - 1) as usize;
        guard.items[index].clone()
    }

    /// Format this expression back into valid CSS syntax.
    pub fn format_css(self) -> String {
        let guard = INTERNER.read().expect("calc interner lock poisoned");
        let index = (self.0.get() - 1) as usize;
        guard
            .items
            .get(index)
            .map_or_else(|| "0px".to_string(), LengthCalc::format_top_level)
    }
}

impl Serialize for CalcId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.expression().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CalcId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        LengthCalc::deserialize(deserializer).map(intern_calc)
    }
}
