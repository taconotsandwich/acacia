//! Typed math functions: `calc()`, `min()`, `max()`, and `clamp()`.
//!
//! A math function parses into an expression tree whose leaves carry the
//! dimension they were written with, and the tree is evaluated in that typed
//! form (CSS Values 4 § 10.9): `+`, `-`, `min()`, `max()` and `clamp()` take
//! terms of one type, `*` adds the powers of its operands' types and `/`
//! subtracts them, so `calc(10px / 2px)` is the number 5 and
//! `calc(10px * 10px / 5px)` a length. Only the whole function must come out
//! as one simple type. Expressions without percentages fold immediately
//! (`px`, `%`, number, angle, time), while length expressions that need a
//! percentage basis are interned as [`CalcId`] handles and evaluated against
//! layout percentage bases.
//!
//! The inset properties also read `anchor()` (CSS Anchor Positioning 1
//! § 3.2) as a length, alone or as a term of a math function. It stays in the
//! interned tree until layout measures the anchor it names; anywhere else it
//! is no value at all.

mod length_calc;

use cssparser::{ParseError, Parser, Token};

pub use length_calc::{AnchorSide, AnchorSize, CalcId, LengthCalc};

/// Evaluated result of a CSS math function for a `<length-percentage>` consumer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum LengthResult {
    Px(f32),
    Percent(f32),
    Mixed(CalcId),
}

/// A math result, in the one dimension it carries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    /// A dimensionless number.
    Number(f32),
    /// A length in logical pixels.
    Px(f32),
    /// A percentage, on the same 0-to-100 scale as the computed values that
    /// take one.
    Percent(f32),
    /// An angle in degrees, whichever unit it was written in.
    Deg(f32),
    /// A duration in seconds, whichever unit it was written in.
    Seconds(f32),
}

impl Value {
    /// The magnitude and type of this value.
    fn typed(self) -> Typed {
        let (scalar, ty) = match self {
            Self::Number(value) => (value, CalcType::NUMBER),
            Self::Px(value) => (value, CalcType::LENGTH),
            Self::Percent(value) => (value, CalcType::PERCENT),
            Self::Deg(value) => (value, CalcType::ANGLE),
            Self::Seconds(value) => (value, CalcType::TIME),
        };
        Typed { scalar, ty }
    }
}

/// Why a math expression has no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathError {
    /// Operands whose types do not combine, such as `10px + 5`, or a whole
    /// expression that is no one simple type, such as `calc(2px * 3px)`.
    Dimension,
    /// A divisor that is zero.
    DivideByZero,
    /// A result that is not a finite number.
    NotFinite,
    /// An `anchor()`, whose length only layout can measure.
    Anchored,
}

/// The type of a math expression (CSS Values 4 § 10.9): the power each
/// base type is raised to in it. A number has none, `10px` is a length to the
/// first power and `10px * 10px` to the second.
///
/// A percentage is a base type of its own where nothing resolves it, and the
/// length it stands for where it resolves against one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CalcType {
    length: i8,
    angle: i8,
    time: i8,
    percent: i8,
}

impl CalcType {
    const NUMBER: Self = Self {
        length: 0,
        angle: 0,
        time: 0,
        percent: 0,
    };
    const LENGTH: Self = Self {
        length: 1,
        ..Self::NUMBER
    };
    const ANGLE: Self = Self {
        angle: 1,
        ..Self::NUMBER
    };
    const TIME: Self = Self {
        time: 1,
        ..Self::NUMBER
    };
    const PERCENT: Self = Self {
        percent: 1,
        ..Self::NUMBER
    };

    /// The type of a product of `self` and `other`, or of a quotient when
    /// `other` is the divisor's type raised to the minus first power.
    fn product(self, other: Self, sign: i8) -> Result<Self, MathError> {
        let power = |left: i8, right: i8| {
            right
                .checked_mul(sign)
                .and_then(|right| left.checked_add(right))
                .ok_or(MathError::Dimension)
        };
        Ok(Self {
            length: power(self.length, other.length)?,
            angle: power(self.angle, other.angle)?,
            time: power(self.time, other.time)?,
            percent: power(self.percent, other.percent)?,
        })
    }

    /// The type of a sum, `min()`, `max()` or `clamp()` of terms of `self` and
    /// `other`, which must be the same.
    fn matching(self, other: Self) -> Result<Self, MathError> {
        (self == other).then_some(self).ok_or(MathError::Dimension)
    }
}

/// A value part way through evaluation: its magnitude, and a type that may
/// be any product of powers.
#[derive(Debug, Clone, Copy)]
struct Typed {
    scalar: f32,
    ty: CalcType,
}

impl Typed {
    /// The value this is, once nothing is left to combine it with: only a
    /// number, a length, a percentage, an angle or a time is one.
    fn value(self) -> Result<Value, MathError> {
        let Self { scalar, ty } = self;
        match ty {
            CalcType::NUMBER => Ok(Value::Number(scalar)),
            CalcType::LENGTH => Ok(Value::Px(scalar)),
            CalcType::PERCENT => Ok(Value::Percent(scalar)),
            CalcType::ANGLE => Ok(Value::Deg(scalar)),
            CalcType::TIME => Ok(Value::Seconds(scalar)),
            _ => Err(MathError::Dimension),
        }
    }

    /// The value itself, unless its arithmetic left the finite numbers.
    fn finite(self) -> Result<Self, MathError> {
        self.scalar.is_finite().then_some(self).ok_or(MathError::NotFinite)
    }
}

/// One node of a parsed math expression.
///
/// Every operator is binary, so the tree says what the author wrote and in
/// which order: `*` and `/` bind tighter than `+` and `-`, and a parenthesised
/// group is the subtree under it. `min()` and `max()` of more than two
/// arguments fold into nested nodes, which is the same value either way.
#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    /// A number, a length, a percentage, an angle, or a time written in the
    /// expression.
    Leaf(Value),
    /// `left + right`, of one type.
    Sum(Box<Expression>, Box<Expression>),
    /// `left - right`, of one type.
    Difference(Box<Expression>, Box<Expression>),
    /// `left * right`, whose type multiplies theirs.
    Product(Box<Expression>, Box<Expression>),
    /// `left / right`, whose type divides theirs, by a nonzero divisor.
    Quotient(Box<Expression>, Box<Expression>),
    /// The smaller of two arguments of one type.
    Minimum(Box<Expression>, Box<Expression>),
    /// The larger of two arguments of one type.
    Maximum(Box<Expression>, Box<Expression>),
    /// `clamp(minimum, value, maximum)`: the middle of three arguments of one
    /// type.
    Clamped {
        /// The lower bound, which wins over both of the others.
        minimum: Box<Expression>,
        /// The value being bounded.
        value: Box<Expression>,
        /// The upper bound.
        maximum: Box<Expression>,
    },
    /// `anchor()`, a length measured from an anchor's box once layout has
    /// placed it.
    Anchor {
        /// The anchor name it asks for, or `None` for the default anchor.
        name: Option<String>,
        /// The edge of the anchor it measures.
        side: AnchorSide,
        /// The `<length-percentage>` it is where it measures nothing.
        fallback: Option<Box<Expression>>,
    },
    /// `anchor-size()`, a length measured from an anchor's border box size once
    /// layout has placed it.
    AnchorSize {
        /// The anchor name it asks for, or `None` for the default anchor.
        name: Option<String>,
        /// The dimension it measures, or `None` for the property's own axis.
        size: Option<AnchorSize>,
        /// The `<length-percentage>` it is where it measures nothing.
        fallback: Option<Box<Expression>>,
    },
}

impl Expression {
    /// The one value this expression has, or why it has none.
    pub fn evaluate(&self) -> Result<Value, MathError> {
        self.typed()?.value()
    }

    /// The magnitude and type of this subexpression, whatever product of
    /// powers that type is.
    fn typed(&self) -> Result<Typed, MathError> {
        let typed = match self {
            Self::Leaf(value) => value.typed(),
            Self::Sum(left, right) => additive(left.typed()?, right.typed()?, |a, b| a + b)?,
            Self::Difference(left, right) => additive(left.typed()?, right.typed()?, |a, b| a - b)?,
            Self::Product(left, right) => {
                let (left, right) = (left.typed()?, right.typed()?);
                Typed {
                    scalar: left.scalar * right.scalar,
                    ty: left.ty.product(right.ty, 1)?,
                }
            }
            Self::Quotient(left, right) => {
                let (left, right) = (left.typed()?, right.typed()?);
                if right.scalar == 0.0 {
                    return Err(MathError::DivideByZero);
                }
                Typed {
                    scalar: left.scalar / right.scalar,
                    ty: left.ty.product(right.ty, -1)?,
                }
            }
            Self::Minimum(left, right) => additive(left.typed()?, right.typed()?, f32::min)?,
            Self::Maximum(left, right) => additive(left.typed()?, right.typed()?, f32::max)?,
            // `clamp(a, b, c)` is `max(a, min(b, c))`, so the lower bound wins
            // when the two bounds cross.
            Self::Clamped {
                minimum,
                value,
                maximum,
            } => {
                let bounded = additive(value.typed()?, maximum.typed()?, f32::min)?;
                additive(minimum.typed()?, bounded, f32::max)?
            }
            Self::Anchor { .. } | Self::AnchorSize { .. } => return Err(MathError::Anchored),
        };
        typed.finite()
    }
}

/// Two terms of one type combined into one of the same type.
fn additive(left: Typed, right: Typed, combine: fn(f32, f32) -> f32) -> Result<Typed, MathError> {
    Ok(Typed {
        scalar: combine(left.scalar, right.scalar),
        ty: left.ty.matching(right.ty)?,
    })
}

/// The value of the math function written here, or `Err` when there is no whole
/// math function to read or it has no value. The parser is left where it was
/// unless a value is returned.
pub(crate) fn parse<'i>(input: &mut Parser<'i>) -> Result<Value, ()> {
    input.try_parse(|input| parse_expression(input)?.evaluate().map_err(|_| ()))
}

/// Parse a math function as a `<length-percentage>`, retaining expressions
/// that need a percentage basis as [`LengthResult::Mixed`] while folding the
/// rest.
pub(crate) fn parse_length<'i>(input: &mut Parser<'i>) -> Result<LengthResult, ()> {
    length_of(input, Anchors::Refused)
}

/// Parse a `<length-percentage>` of an inset property: a math function as
/// [`parse_length`] reads one, or an `anchor()` / `anchor-size()`.
pub(crate) fn parse_anchored_length<'i>(input: &mut Parser<'i>) -> Result<LengthResult, ()> {
    length_of(input, Anchors::Insets)
}

/// Parse a `<length-percentage>` of a sizing or margin property: a math
/// function as [`parse_length`] reads one, or an `anchor-size()`.
pub(crate) fn parse_anchor_size_length<'i>(input: &mut Parser<'i>) -> Result<LengthResult, ()> {
    length_of(input, Anchors::Sizes)
}

/// Which anchor positioning functions may stand for a length where a math
/// expression is read (CSS Anchor Positioning 1 §§ 3.2, 3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchors {
    Refused,
    /// `anchor-size()` only (sizing properties and margins).
    Sizes,
    /// Both `anchor()` and `anchor-size()` (inset properties).
    Insets,
}

fn length_of<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<LengthResult, ()> {
    input.try_parse(|input| {
        let expression = input.try_parse(|input| function(input, anchors)).map_err(|_| ())?;
        let term = length_term(&expression).map_err(|_| ())?;
        if term.ty != CalcType::LENGTH {
            return Err(());
        }
        Ok(match term.calc {
            LengthCalc::Px(px) => LengthResult::Px(px),
            LengthCalc::Percent(pct) => LengthResult::Percent(pct),
            calc => LengthResult::Mixed(length_calc::intern_calc(calc)),
        })
    })
}

/// One subexpression of a `<length-percentage>` math function: the tree
/// that computes its magnitude once a percentage basis is known, and its
/// type, in which a percentage is the length it resolves against.
///
/// A subexpression without a percentage in it is folded into the one leaf it
/// evaluates to whenever its type is a simple one, so only what has to wait
/// for layout stays a tree.
struct LengthTerm {
    calc: LengthCalc,
    ty: CalcType,
}

impl LengthTerm {
    fn new(calc: LengthCalc, ty: CalcType) -> Result<Self, MathError> {
        if calc.waits_for_layout() {
            return Ok(Self { calc, ty });
        }
        let scalar = calc.magnitude(0.0);
        if !scalar.is_finite() {
            return Err(MathError::NotFinite);
        }
        let calc = match ty {
            CalcType::NUMBER => LengthCalc::Number(scalar),
            CalcType::LENGTH => LengthCalc::Px(scalar),
            CalcType::ANGLE => LengthCalc::Deg(scalar),
            CalcType::TIME => LengthCalc::Seconds(scalar),
            _ => calc,
        };
        Ok(Self { calc, ty })
    }

    /// The leaf `value` is.
    fn leaf(value: Value) -> Result<Self, MathError> {
        value.typed().finite()?;
        let (calc, ty) = match value {
            Value::Number(v) => (LengthCalc::Number(v), CalcType::NUMBER),
            Value::Px(v) => (LengthCalc::Px(v), CalcType::LENGTH),
            Value::Percent(v) => (LengthCalc::Percent(v), CalcType::LENGTH),
            Value::Deg(v) => (LengthCalc::Deg(v), CalcType::ANGLE),
            Value::Seconds(v) => (LengthCalc::Seconds(v), CalcType::TIME),
        };
        Self::new(calc, ty)
    }

    /// The percentage this term is and nothing else, if it is one.
    fn percent(&self) -> Option<f32> {
        match self.calc {
            LengthCalc::Percent(pct) => Some(pct),
            _ => None,
        }
    }

    /// The number this term is, if it is a plain one.
    fn number(&self) -> Option<f32> {
        match self.calc {
            LengthCalc::Number(number) => Some(number),
            _ => None,
        }
    }
}

fn length_term(expr: &Expression) -> Result<LengthTerm, MathError> {
    match expr {
        Expression::Leaf(value) => LengthTerm::leaf(*value),
        Expression::Sum(left, right) => {
            length_additive(length_term(left)?, length_term(right)?, |a, b| a + b, LengthCalc::Sum)
        }
        Expression::Difference(left, right) => length_additive(
            length_term(left)?,
            length_term(right)?,
            |a, b| a - b,
            LengthCalc::Difference,
        ),
        Expression::Product(left, right) => length_product(length_term(left)?, length_term(right)?),
        Expression::Quotient(left, right) => length_quotient(length_term(left)?, length_term(right)?),
        Expression::Minimum(left, right) => {
            length_additive(length_term(left)?, length_term(right)?, f32::min, LengthCalc::Min)
        }
        Expression::Maximum(left, right) => {
            length_additive(length_term(left)?, length_term(right)?, f32::max, LengthCalc::Max)
        }
        Expression::Clamped {
            minimum,
            value,
            maximum,
        } => {
            let (min, val, max) = (length_term(minimum)?, length_term(value)?, length_term(maximum)?);
            let ty = min.ty.matching(val.ty)?.matching(max.ty)?;
            if let (Some(lo), Some(v), Some(hi)) = (min.percent(), val.percent(), max.percent()) {
                return finite_percent(v.min(hi).max(lo));
            }
            LengthTerm::new(
                LengthCalc::Clamp {
                    min: Box::new(min.calc),
                    val: Box::new(val.calc),
                    max: Box::new(max.calc),
                },
                ty,
            )
        }
        Expression::Anchor { name, side, fallback } => {
            let fallback = match fallback {
                Some(fallback) => {
                    let term = length_term(fallback)?;
                    term.ty.matching(CalcType::LENGTH)?;
                    Some(Box::new(term.calc))
                }
                None => None,
            };
            LengthTerm::new(
                LengthCalc::Anchor {
                    name: name.clone(),
                    side: *side,
                    fallback,
                },
                CalcType::LENGTH,
            )
        }
        Expression::AnchorSize { name, size, fallback } => {
            let fallback = match fallback {
                Some(fallback) => {
                    let term = length_term(fallback)?;
                    term.ty.matching(CalcType::LENGTH)?;
                    Some(Box::new(term.calc))
                }
                None => None,
            };
            LengthTerm::new(
                LengthCalc::AnchorSize {
                    name: name.clone(),
                    size: *size,
                    fallback,
                },
                CalcType::LENGTH,
            )
        }
    }
}

/// A sum, difference, `min()` or `max()` of two terms of one type. Two
/// percentages fold into one, as two terms without percentages do.
fn length_additive(
    left: LengthTerm,
    right: LengthTerm,
    combine: fn(f32, f32) -> f32,
    node: fn(Box<LengthCalc>, Box<LengthCalc>) -> LengthCalc,
) -> Result<LengthTerm, MathError> {
    let ty = left.ty.matching(right.ty)?;
    if let (Some(a), Some(b)) = (left.percent(), right.percent()) {
        return finite_percent(combine(a, b));
    }
    LengthTerm::new(node(Box::new(left.calc), Box::new(right.calc)), ty)
}

/// A product, scaling by a plain number where one side is one.
fn length_product(left: LengthTerm, right: LengthTerm) -> Result<LengthTerm, MathError> {
    let ty = left.ty.product(right.ty, 1)?;
    let (scaled, factor) = match (left.number(), right.number()) {
        (Some(factor), _) => (right, factor),
        (None, Some(factor)) => (left, factor),
        (None, None) => {
            return LengthTerm::new(LengthCalc::Product(Box::new(left.calc), Box::new(right.calc)), ty);
        }
    };
    if let Some(pct) = scaled.percent() {
        return finite_percent(pct * factor);
    }
    LengthTerm::new(LengthCalc::Scale(Box::new(scaled.calc), factor), ty)
}

/// A quotient, dividing by a plain number where the divisor is one. A divisor
/// that is zero where it is written has no quotient.
fn length_quotient(left: LengthTerm, right: LengthTerm) -> Result<LengthTerm, MathError> {
    let ty = left.ty.product(right.ty, -1)?;
    if !right.calc.waits_for_layout() && right.calc.magnitude(0.0) == 0.0 {
        return Err(MathError::DivideByZero);
    }
    if let Some(divisor) = right.number() {
        if let Some(pct) = left.percent() {
            return finite_percent(pct / divisor);
        }
        return LengthTerm::new(LengthCalc::Divide(Box::new(left.calc), divisor), ty);
    }
    LengthTerm::new(LengthCalc::Quotient(Box::new(left.calc), Box::new(right.calc)), ty)
}

/// The percentage `pct`, a length where it resolves against one.
fn finite_percent(pct: f32) -> Result<LengthTerm, MathError> {
    pct.is_finite()
        .then_some(LengthTerm {
            calc: LengthCalc::Percent(pct),
            ty: CalcType::LENGTH,
        })
        .ok_or(MathError::NotFinite)
}

/// The expression tree of the math function written here, unevaluated. The
/// parser is left where it was unless a tree is returned.
pub(crate) fn parse_expression<'i>(input: &mut Parser<'i>) -> Result<Expression, ()> {
    input
        .try_parse(|input| function(input, Anchors::Refused))
        .map_err(|_: ParseError<()>| ())
}

/// `calc()`, `min()`, `max()`, or `clamp()`, whichever is written here, or
/// `anchor()` where `anchors` allows one.
fn function<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Expression, ParseError<()>> {
    let name = input.expect_function()?.clone();
    if name.eq_ignore_ascii_case("calc") {
        return input.parse_nested_block(|input| sum(input, anchors));
    }
    if name.eq_ignore_ascii_case("min") {
        return folded(arguments(input, anchors)?, Expression::Minimum).ok_or_else(|| ParseError::custom(()));
    }
    if name.eq_ignore_ascii_case("max") {
        return folded(arguments(input, anchors)?, Expression::Maximum).ok_or_else(|| ParseError::custom(()));
    }
    if name.eq_ignore_ascii_case("clamp") {
        let [minimum, value, maximum] =
            <[Expression; 3]>::try_from(arguments(input, anchors)?).map_err(|_| ParseError::<()>::custom(()))?;
        return Ok(Expression::Clamped {
            minimum: Box::new(minimum),
            value: Box::new(value),
            maximum: Box::new(maximum),
        });
    }
    if anchors == Anchors::Insets && name.eq_ignore_ascii_case("anchor") {
        return input.parse_nested_block(|input| anchor_arguments(input, anchors));
    }
    if matches!(anchors, Anchors::Insets | Anchors::Sizes) && name.eq_ignore_ascii_case("anchor-size") {
        return input.parse_nested_block(|input| anchor_size_arguments(input, anchors));
    }
    Err(ParseError::custom(()))
}

/// The arguments of `anchor()`: `<anchor-name>? && <anchor-side>`, then an
/// optional fallback `<length-percentage>`, which may itself read an anchor.
fn anchor_arguments<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Expression, ParseError<()>> {
    let mut name = None;
    let mut side = None;
    while name.is_none() || side.is_none() {
        if name.is_none()
            && let Ok(dashed) = input.try_parse(crate::parser::advanced::parse_dashed_ident)
        {
            name = Some(dashed);
        } else if side.is_none()
            && let Ok(edge) = input.try_parse(anchor_side)
        {
            side = Some(edge);
        } else {
            break;
        }
    }
    let side = side.ok_or_else(|| ParseError::custom(()))?;
    let fallback = if input.try_parse(|input| input.expect_comma()).is_ok() {
        Some(Box::new(anchor_fallback(input, anchors)?))
    } else {
        None
    };
    Ok(Expression::Anchor { name, side, fallback })
}

/// The arguments of `anchor-size()`: `[ <anchor-name> || <anchor-size> ]?`,
/// then an optional fallback `<length-percentage>`.
fn anchor_size_arguments<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Expression, ParseError<()>> {
    let mut name = None;
    let mut size = None;
    while name.is_none() || size.is_none() {
        if name.is_none()
            && let Ok(dashed) = input.try_parse(crate::parser::advanced::parse_dashed_ident)
        {
            name = Some(dashed);
        } else if size.is_none()
            && let Ok(dim) = input.try_parse(anchor_size_keyword)
        {
            size = Some(dim);
        } else {
            break;
        }
    }
    let fallback = if input.try_parse(|input| input.expect_comma()).is_ok() {
        if name.is_none() && size.is_none() {
            return Err(ParseError::custom(()));
        }
        Some(Box::new(anchor_fallback(input, anchors)?))
    } else {
        None
    };
    Ok(Expression::AnchorSize { name, size, fallback })
}

fn anchor_size_keyword<'i>(input: &mut Parser<'i>) -> Result<AnchorSize, ParseError<()>> {
    match input.next()? {
        Token::Ident(keyword) => AnchorSize::named(keyword).ok_or_else(|| ParseError::custom(())),
        _ => Err(ParseError::custom(())),
    }
}

/// `<anchor-side>`: a keyword, or a `<percentage>`, which a math function
/// may write.
fn anchor_side<'i>(input: &mut Parser<'i>) -> Result<AnchorSide, ParseError<()>> {
    let math = input.try_parse(|input| match parse(input)? {
        Value::Percent(pct) => Ok(pct),
        _ => Err(()),
    });
    if let Ok(pct) = math {
        return Ok(AnchorSide::Percent(pct));
    }
    match input.next()? {
        Token::Ident(keyword) => AnchorSide::named(keyword).ok_or_else(|| ParseError::custom(())),
        Token::Percentage { unit_value, .. } => Ok(AnchorSide::Percent(unit_value * 100.0)),
        _ => Err(ParseError::custom(())),
    }
}

/// The fallback of `anchor()` or `anchor-size()`: one `<length-percentage>`,
/// where a unitless zero is a length as it is outside a math function.
fn anchor_fallback<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Expression, ParseError<()>> {
    if let Ok(nested) = input.try_parse(|input| function(input, anchors)) {
        return Ok(nested);
    }
    match input.next()?.clone() {
        Token::Number { value: 0.0, .. } => Ok(Expression::Leaf(Value::Px(0.0))),
        Token::Percentage { unit_value, .. } => Ok(Expression::Leaf(Value::Percent(unit_value * 100.0))),
        Token::Dimension { value, ref unit, .. } => crate::dimension::in_absolute_length_unit(value, unit)
            .map(|px| Expression::Leaf(Value::Px(px)))
            .ok_or_else(|| ParseError::custom(())),
        _ => Err(ParseError::custom(())),
    }
}

/// The comma-separated arguments of a math function, each a whole sum.
fn arguments<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Vec<Expression>, ParseError<()>> {
    input.parse_nested_block(|input| input.parse_comma_separated(|input| sum(input, anchors)))
}

/// Fold arguments into left-nested binary nodes. `None` when there are none:
/// `min()` picks nothing from nothing.
fn folded(arguments: Vec<Expression>, node: fn(Box<Expression>, Box<Expression>) -> Expression) -> Option<Expression> {
    arguments
        .into_iter()
        .reduce(|left, right| node(Box::new(left), Box::new(right)))
}

/// `<calc-sum>`: products joined by `+` and `-`, left to right.
fn sum<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Expression, ParseError<()>> {
    let mut left = product(input, anchors)?;
    while let Ok(operator) = input.try_parse(additive_operator) {
        let right = product(input, anchors)?;
        let (left_side, right_side) = (Box::new(left), Box::new(right));
        left = match operator {
            '+' => Expression::Sum(left_side, right_side),
            _ => Expression::Difference(left_side, right_side),
        };
    }
    Ok(left)
}

/// The value a dimension token carries, when its unit is one this engine
/// reads.
///
/// Angles and times are normalized here exactly as they are outside a math
/// function, and by the same reading: `calc(1turn / 4)` and `90deg` are the
/// same quarter turn.
fn dimension_leaf(value: f32, unit: &str) -> Option<Value> {
    if let Some(px) = crate::dimension::in_absolute_length_unit(value, unit) {
        return Some(Value::Px(px));
    }
    if let Some(angle) = crate::dimension::in_angle_unit(value, unit) {
        return Some(Value::Deg(angle.degrees()));
    }
    crate::dimension::in_time_unit(value, unit).map(Value::Seconds)
}

/// A `+` or `-` with the whitespace CSS requires on both sides of it.
///
/// The space is part of the operator: the tokenizer reads `10px -5px` as two
/// lengths in a row, which is no expression at all, while `10px - 5px` is a
/// subtraction. Skipping whitespace here would make the two the same.
fn additive_operator<'i>(input: &mut Parser<'i>) -> Result<char, ParseError<()>> {
    match input.next_including_whitespace()? {
        Token::WhiteSpace(_) => {}
        _ => return Err(ParseError::custom(())),
    }
    let operator = match input.next_including_whitespace()? {
        Token::Delim(delimiter @ ('+' | '-')) => *delimiter,
        _ => return Err(ParseError::custom(())),
    };
    match input.next_including_whitespace()? {
        Token::WhiteSpace(_) => Ok(operator),
        _ => Err(ParseError::custom(())),
    }
}

/// `<calc-product>`: values joined by `*` and `/`, which bind tighter than `+`
/// and `-` and need no whitespace around them.
fn product<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Expression, ParseError<()>> {
    let mut left = value(input, anchors)?;
    while let Ok(operator) = input.try_parse(multiplicative_operator) {
        let right = value(input, anchors)?;
        let (left_side, right_side) = (Box::new(left), Box::new(right));
        left = match operator {
            '*' => Expression::Product(left_side, right_side),
            _ => Expression::Quotient(left_side, right_side),
        };
    }
    Ok(left)
}

fn multiplicative_operator<'i>(input: &mut Parser<'i>) -> Result<char, ParseError<()>> {
    match input.next()? {
        Token::Delim(delimiter @ ('*' | '/')) => Ok(*delimiter),
        _ => Err(ParseError::custom(())),
    }
}

/// `<calc-value>`: a leaf, a parenthesised sum, or a nested math function.
///
/// A unitless zero is a number here and nothing else. Outside a math function
/// `0` is also a length, but inside one that shortcut would make `calc(0 + 1px)`
/// mean two different things depending on which side the zero fell.
fn value<'i>(input: &mut Parser<'i>, anchors: Anchors) -> Result<Expression, ParseError<()>> {
    if let Ok(nested) = input.try_parse(|input| function(input, anchors)) {
        return Ok(nested);
    }
    let token = input.next()?.clone();
    match token {
        Token::Number { value, .. } => Ok(Expression::Leaf(Value::Number(value))),
        Token::Percentage { unit_value, .. } => Ok(Expression::Leaf(Value::Percent(unit_value * 100.0))),
        Token::Dimension { value, ref unit, .. } => dimension_leaf(value, unit)
            .map(Expression::Leaf)
            .ok_or_else(|| ParseError::custom(())),
        Token::ParenthesisBlock => input.parse_nested_block(|input| sum(input, anchors)),
        _ => Err(ParseError::unexpected_token()),
    }
}

#[cfg(test)]
#[path = "tests/calc/mod.rs"]
mod tests;
