//! Interned mixed length-percentage `calc()` expressions and Taffy handles.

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
}

impl LengthCalc {
    /// Evaluate against `basis` (the percentage reference length in pixels).
    pub fn evaluate(&self, basis: f32) -> f32 {
        let raw = match self {
            Self::Px(px) => *px,
            Self::Percent(pct) => basis * pct / 100.0,
            Self::Sum(a, b) => a.evaluate(basis) + b.evaluate(basis),
            Self::Difference(a, b) => a.evaluate(basis) - b.evaluate(basis),
            Self::Scale(a, factor) => a.evaluate(basis) * *factor,
            Self::Divide(a, divisor) => a.evaluate(basis) / *divisor,
            Self::Min(a, b) => a.evaluate(basis).min(b.evaluate(basis)),
            Self::Max(a, b) => a.evaluate(basis).max(b.evaluate(basis)),
            Self::Clamp { min, val, max } => {
                let lo = min.evaluate(basis);
                let hi = max.evaluate(basis);
                val.evaluate(basis).min(hi).max(lo)
            }
        };
        if raw.is_finite() { raw } else { 0.0 }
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

    /// Encode as an 8-byte-aligned non-null opaque pointer handle for `taffy`'s `CompactLength::calc`.
    pub fn to_taffy_ptr(self) -> *const () {
        // Shift left by 3 bits so the low 3 tag bits required by Taffy's
        // `CompactLength::calc` are always zero and the handle stays non-null.
        let addr = (self.0.get() as usize) << 3;
        std::ptr::without_provenance(addr)
    }

    /// Decode an opaque handle produced by [`Self::to_taffy_ptr`].
    pub fn from_taffy_ptr(ptr: *const ()) -> Option<Self> {
        let addr = ptr.addr();
        if addr == 0 || (addr & 0b111) != 0 {
            return None;
        }
        let raw = u32::try_from(addr >> 3).ok()?;
        NonZeroU32::new(raw).map(Self)
    }
}

/// Evaluate an opaque Taffy `calc()` pointer produced by [`CalcId::to_taffy_ptr`].
pub fn resolve_taffy_ptr(ptr: *const (), basis: f32) -> f32 {
    CalcId::from_taffy_ptr(ptr).map_or(0.0, |id| id.evaluate(basis))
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
