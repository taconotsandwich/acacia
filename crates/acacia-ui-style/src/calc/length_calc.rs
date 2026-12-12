//! Interned mixed length-percentage `calc()` expressions.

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

/// Unevaluated length-percentage arithmetic tree retained when pixels and
/// percentages cannot fold until layout supplies a percentage basis.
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
}

impl LengthCalc {
    /// Evaluate against `basis` (the percentage reference length in pixels).
    /// A result that is not a finite number is zero.
    pub fn evaluate(&self, basis: f32) -> f32 {
        let raw = self.magnitude(basis);
        if raw.is_finite() { raw } else { 0.0 }
    }

    /// The magnitude this node computes against `basis`, finite or not.
    pub(crate) fn magnitude(&self, basis: f32) -> f32 {
        match self {
            Self::Px(value) | Self::Number(value) | Self::Deg(value) | Self::Seconds(value) => *value,
            Self::Percent(pct) => basis * pct / 100.0,
            Self::Sum(a, b) => a.magnitude(basis) + b.magnitude(basis),
            Self::Difference(a, b) => a.magnitude(basis) - b.magnitude(basis),
            Self::Scale(a, factor) => a.magnitude(basis) * *factor,
            Self::Divide(a, divisor) => a.magnitude(basis) / *divisor,
            Self::Product(a, b) => a.magnitude(basis) * b.magnitude(basis),
            Self::Quotient(a, b) => a.magnitude(basis) / b.magnitude(basis),
            Self::Min(a, b) => a.magnitude(basis).min(b.magnitude(basis)),
            Self::Max(a, b) => a.magnitude(basis).max(b.magnitude(basis)),
            Self::Clamp { min, val, max } => {
                let lo = min.magnitude(basis);
                let hi = max.magnitude(basis);
                val.magnitude(basis).min(hi).max(lo)
            }
        }
    }

    /// Whether a percentage is anywhere in this tree, so its magnitude waits
    /// for a basis.
    pub(crate) fn reads_percentage(&self) -> bool {
        match self {
            Self::Percent(_) => true,
            Self::Px(_) | Self::Number(_) | Self::Deg(_) | Self::Seconds(_) => false,
            Self::Scale(a, _) | Self::Divide(a, _) => a.reads_percentage(),
            Self::Sum(a, b)
            | Self::Difference(a, b)
            | Self::Product(a, b)
            | Self::Quotient(a, b)
            | Self::Min(a, b)
            | Self::Max(a, b) => a.reads_percentage() || b.reads_percentage(),
            Self::Clamp { min, val, max } => min.reads_percentage() || val.reads_percentage() || max.reads_percentage(),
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
