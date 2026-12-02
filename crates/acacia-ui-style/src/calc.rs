//! Typed math functions: `calc()`, `min()`, `max()`, and `clamp()`.
//!
//! A math function parses into an expression tree whose leaves carry the
//! dimension they were written with, and the tree is evaluated in that typed
//! form. Pure same-dimension expressions fold immediately (`px`, `%`, number,
//! angle, time), while mixed pixel and percentage length expressions are
//! interned as [`CalcId`] handles and evaluated against layout percentage bases.

mod length_calc;

use cssparser::{ParseError, Parser, Token};

pub use length_calc::{CalcId, LengthCalc, resolve_taffy_ptr};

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
    /// The magnitude, without its dimension.
    fn scalar(self) -> f32 {
        match self {
            Self::Number(value) | Self::Px(value) | Self::Percent(value) | Self::Deg(value) | Self::Seconds(value) => {
                value
            }
        }
    }

    /// The same dimension, carrying `scalar` instead.
    fn carrying(self, scalar: f32) -> Self {
        match self {
            Self::Number(_) => Self::Number(scalar),
            Self::Px(_) => Self::Px(scalar),
            Self::Percent(_) => Self::Percent(scalar),
            Self::Deg(_) => Self::Deg(scalar),
            Self::Seconds(_) => Self::Seconds(scalar),
        }
    }

    /// Whether two values are of one dimension, and so can be added, compared,
    /// or chosen between.
    fn shares_dimension_with(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// The value itself, unless its arithmetic left the finite numbers.
    fn finite(self) -> Result<Self, MathError> {
        self.scalar().is_finite().then_some(self).ok_or(MathError::NotFinite)
    }
}

/// Why a math expression has no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathError {
    /// Operands whose dimensions do not combine, such as `10px + 5`.
    Dimension,
    /// A divisor that is zero.
    DivideByZero,
    /// A result that is not a finite number.
    NotFinite,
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
    /// `left + right`, of one dimension.
    Sum(Box<Expression>, Box<Expression>),
    /// `left - right`, of one dimension.
    Difference(Box<Expression>, Box<Expression>),
    /// `left * right`, where one side is a number.
    Product(Box<Expression>, Box<Expression>),
    /// `left / right`, where the divisor is a nonzero number.
    Quotient(Box<Expression>, Box<Expression>),
    /// The smaller of two arguments of one dimension.
    Minimum(Box<Expression>, Box<Expression>),
    /// The larger of two arguments of one dimension.
    Maximum(Box<Expression>, Box<Expression>),
    /// `clamp(minimum, value, maximum)`: the middle of three arguments of one
    /// dimension.
    Clamped {
        /// The lower bound, which wins over both of the others.
        minimum: Box<Expression>,
        /// The value being bounded.
        value: Box<Expression>,
        /// The upper bound.
        maximum: Box<Expression>,
    },
}

impl Expression {
    /// The one value this expression has, or why it has none.
    pub fn evaluate(&self) -> Result<Value, MathError> {
        let value = match self {
            Self::Leaf(value) => *value,
            Self::Sum(left, right) => added(left.evaluate()?, right.evaluate()?)?,
            Self::Difference(left, right) => {
                let right = right.evaluate()?;
                added(left.evaluate()?, right.carrying(-right.scalar()))?
            }
            Self::Product(left, right) => multiplied(left.evaluate()?, right.evaluate()?)?,
            Self::Quotient(left, right) => divided(left.evaluate()?, right.evaluate()?)?,
            Self::Minimum(left, right) => chosen(left.evaluate()?, right.evaluate()?, f32::min)?,
            Self::Maximum(left, right) => chosen(left.evaluate()?, right.evaluate()?, f32::max)?,
            // `clamp(a, b, c)` is `max(a, min(b, c))`, so the lower bound wins
            // when the two bounds cross.
            Self::Clamped {
                minimum,
                value,
                maximum,
            } => {
                let bounded = chosen(value.evaluate()?, maximum.evaluate()?, f32::min)?;
                chosen(minimum.evaluate()?, bounded, f32::max)?
            }
        };
        value.finite()
    }
}

fn added(left: Value, right: Value) -> Result<Value, MathError> {
    left.shares_dimension_with(right)
        .then(|| left.carrying(left.scalar() + right.scalar()))
        .ok_or(MathError::Dimension)
}

/// Multiplication scales a value by a number: two lengths have no product,
/// because there is no area in CSS.
fn multiplied(left: Value, right: Value) -> Result<Value, MathError> {
    match (left, right) {
        (Value::Number(factor), scaled) | (scaled, Value::Number(factor)) => {
            Ok(scaled.carrying(scaled.scalar() * factor))
        }
        _ => Err(MathError::Dimension),
    }
}

/// Division divides by a number and keeps the dividend's dimension: `10px / 2`
/// is a length, and `10 / 2px` is nothing.
fn divided(left: Value, right: Value) -> Result<Value, MathError> {
    let Value::Number(divisor) = right else {
        return Err(MathError::Dimension);
    };
    if divisor == 0.0 {
        return Err(MathError::DivideByZero);
    }
    Ok(left.carrying(left.scalar() / divisor))
}

fn chosen(left: Value, right: Value, pick: fn(f32, f32) -> f32) -> Result<Value, MathError> {
    left.shares_dimension_with(right)
        .then(|| left.carrying(pick(left.scalar(), right.scalar())))
        .ok_or(MathError::Dimension)
}

/// The value of the math function written here, or `Err` when there is no whole
/// math function to read or it has no value. The parser is left where it was
/// unless a value is returned.
pub(crate) fn parse<'i>(input: &mut Parser<'i>) -> Result<Value, ()> {
    input.try_parse(|input| parse_expression(input)?.evaluate().map_err(|_| ()))
}

/// Parse a math function as a `<length-percentage>`, retaining mixed `px` and
/// `%` combinations as [`LengthResult::Mixed`] while folding pure constants.
pub(crate) fn parse_length<'i>(input: &mut Parser<'i>) -> Result<LengthResult, ()> {
    input.try_parse(|input| {
        let expr = parse_expression(input)?;
        match eval_length(&expr).map_err(|_| ())? {
            EvalLength::Px(px) => Ok(LengthResult::Px(px)),
            EvalLength::Percent(pct) => Ok(LengthResult::Percent(pct)),
            EvalLength::Mixed(calc) => Ok(LengthResult::Mixed(length_calc::intern_calc(calc))),
            EvalLength::Number(_) => Err(()),
        }
    })
}

enum EvalLength {
    Number(f32),
    Px(f32),
    Percent(f32),
    Mixed(LengthCalc),
}

impl EvalLength {
    fn into_calc(self) -> Result<LengthCalc, MathError> {
        match self {
            Self::Px(px) => Ok(LengthCalc::Px(px)),
            Self::Percent(pct) => Ok(LengthCalc::Percent(pct)),
            Self::Mixed(calc) => Ok(calc),
            Self::Number(_) => Err(MathError::Dimension),
        }
    }
}

fn eval_length(expr: &Expression) -> Result<EvalLength, MathError> {
    match expr {
        Expression::Leaf(value) => match *value {
            Value::Number(v) if v.is_finite() => Ok(EvalLength::Number(v)),
            Value::Px(v) if v.is_finite() => Ok(EvalLength::Px(v)),
            Value::Percent(v) if v.is_finite() => Ok(EvalLength::Percent(v)),
            Value::Deg(_) | Value::Seconds(_) => Err(MathError::Dimension),
            _ => Err(MathError::NotFinite),
        },
        Expression::Sum(left, right) => combine_additive(eval_length(left)?, eval_length(right)?, true),
        Expression::Difference(left, right) => combine_additive(eval_length(left)?, eval_length(right)?, false),
        Expression::Product(left, right) => combine_scale(eval_length(left)?, eval_length(right)?),
        Expression::Quotient(left, right) => combine_divide(eval_length(left)?, eval_length(right)?),
        Expression::Minimum(left, right) => combine_minmax(eval_length(left)?, eval_length(right)?, true),
        Expression::Maximum(left, right) => combine_minmax(eval_length(left)?, eval_length(right)?, false),
        Expression::Clamped {
            minimum,
            value,
            maximum,
        } => {
            let min_v = eval_length(minimum)?;
            let val_v = eval_length(value)?;
            let max_v = eval_length(maximum)?;
            match (min_v, val_v, max_v) {
                (EvalLength::Number(lo), EvalLength::Number(v), EvalLength::Number(hi)) => {
                    check_finite(v.min(hi).max(lo)).map(EvalLength::Number)
                }
                (EvalLength::Px(lo), EvalLength::Px(v), EvalLength::Px(hi)) => {
                    check_finite(v.min(hi).max(lo)).map(EvalLength::Px)
                }
                (EvalLength::Percent(lo), EvalLength::Percent(v), EvalLength::Percent(hi)) => {
                    check_finite(v.min(hi).max(lo)).map(EvalLength::Percent)
                }
                (lo, v, hi) => Ok(EvalLength::Mixed(LengthCalc::Clamp {
                    min: Box::new(lo.into_calc()?),
                    val: Box::new(v.into_calc()?),
                    max: Box::new(hi.into_calc()?),
                })),
            }
        }
    }
}

fn check_finite(v: f32) -> Result<f32, MathError> {
    v.is_finite().then_some(v).ok_or(MathError::NotFinite)
}

fn combine_additive(left: EvalLength, right: EvalLength, add: bool) -> Result<EvalLength, MathError> {
    let apply = |a: f32, b: f32| if add { a + b } else { a - b };
    match (left, right) {
        (EvalLength::Number(a), EvalLength::Number(b)) => check_finite(apply(a, b)).map(EvalLength::Number),
        (EvalLength::Px(a), EvalLength::Px(b)) => check_finite(apply(a, b)).map(EvalLength::Px),
        (EvalLength::Percent(a), EvalLength::Percent(b)) => check_finite(apply(a, b)).map(EvalLength::Percent),
        (a, b) => {
            let lc = Box::new(a.into_calc()?);
            let rc = Box::new(b.into_calc()?);
            Ok(EvalLength::Mixed(if add {
                LengthCalc::Sum(lc, rc)
            } else {
                LengthCalc::Difference(lc, rc)
            }))
        }
    }
}

fn combine_scale(left: EvalLength, right: EvalLength) -> Result<EvalLength, MathError> {
    match (left, right) {
        (EvalLength::Number(a), EvalLength::Number(b)) => check_finite(a * b).map(EvalLength::Number),
        (EvalLength::Number(factor), EvalLength::Px(px)) | (EvalLength::Px(px), EvalLength::Number(factor)) => {
            check_finite(px * factor).map(EvalLength::Px)
        }
        (EvalLength::Number(factor), EvalLength::Percent(pct))
        | (EvalLength::Percent(pct), EvalLength::Number(factor)) => check_finite(pct * factor).map(EvalLength::Percent),
        (EvalLength::Number(factor), EvalLength::Mixed(expr))
        | (EvalLength::Mixed(expr), EvalLength::Number(factor)) => {
            Ok(EvalLength::Mixed(LengthCalc::Scale(Box::new(expr), factor)))
        }
        _ => Err(MathError::Dimension),
    }
}

fn combine_divide(left: EvalLength, right: EvalLength) -> Result<EvalLength, MathError> {
    let EvalLength::Number(divisor) = right else {
        return Err(MathError::Dimension);
    };
    if divisor == 0.0 {
        return Err(MathError::DivideByZero);
    }
    match left {
        EvalLength::Number(a) => check_finite(a / divisor).map(EvalLength::Number),
        EvalLength::Px(a) => check_finite(a / divisor).map(EvalLength::Px),
        EvalLength::Percent(a) => check_finite(a / divisor).map(EvalLength::Percent),
        EvalLength::Mixed(expr) => Ok(EvalLength::Mixed(LengthCalc::Divide(Box::new(expr), divisor))),
    }
}

fn combine_minmax(left: EvalLength, right: EvalLength, is_min: bool) -> Result<EvalLength, MathError> {
    let pick = |a: f32, b: f32| if is_min { a.min(b) } else { a.max(b) };
    match (left, right) {
        (EvalLength::Number(a), EvalLength::Number(b)) => check_finite(pick(a, b)).map(EvalLength::Number),
        (EvalLength::Px(a), EvalLength::Px(b)) => check_finite(pick(a, b)).map(EvalLength::Px),
        (EvalLength::Percent(a), EvalLength::Percent(b)) => check_finite(pick(a, b)).map(EvalLength::Percent),
        (a, b) => {
            let lc = Box::new(a.into_calc()?);
            let rc = Box::new(b.into_calc()?);
            Ok(EvalLength::Mixed(if is_min {
                LengthCalc::Min(lc, rc)
            } else {
                LengthCalc::Max(lc, rc)
            }))
        }
    }
}

/// The expression tree of the math function written here, unevaluated. The
/// parser is left where it was unless a tree is returned.
pub(crate) fn parse_expression<'i>(input: &mut Parser<'i>) -> Result<Expression, ()> {
    input.try_parse(function).map_err(|_: ParseError<()>| ())
}

/// `calc()`, `min()`, `max()`, or `clamp()`, whichever is written here.
fn function<'i>(input: &mut Parser<'i>) -> Result<Expression, ParseError<()>> {
    let name = input.expect_function()?.clone();
    if name.eq_ignore_ascii_case("calc") {
        return input.parse_nested_block(sum);
    }
    if name.eq_ignore_ascii_case("min") {
        return folded(arguments(input)?, Expression::Minimum).ok_or_else(|| ParseError::custom(()));
    }
    if name.eq_ignore_ascii_case("max") {
        return folded(arguments(input)?, Expression::Maximum).ok_or_else(|| ParseError::custom(()));
    }
    if name.eq_ignore_ascii_case("clamp") {
        let [minimum, value, maximum] =
            <[Expression; 3]>::try_from(arguments(input)?).map_err(|_| ParseError::<()>::custom(()))?;
        return Ok(Expression::Clamped {
            minimum: Box::new(minimum),
            value: Box::new(value),
            maximum: Box::new(maximum),
        });
    }
    Err(ParseError::custom(()))
}

/// The comma-separated arguments of a math function, each a whole sum.
fn arguments<'i>(input: &mut Parser<'i>) -> Result<Vec<Expression>, ParseError<()>> {
    input.parse_nested_block(comma_separated_sums)
}

fn comma_separated_sums<'i>(input: &mut Parser<'i>) -> Result<Vec<Expression>, ParseError<()>> {
    input.parse_comma_separated(sum)
}

/// Fold arguments into left-nested binary nodes. `None` when there are none:
/// `min()` picks nothing from nothing.
fn folded(arguments: Vec<Expression>, node: fn(Box<Expression>, Box<Expression>) -> Expression) -> Option<Expression> {
    arguments
        .into_iter()
        .reduce(|left, right| node(Box::new(left), Box::new(right)))
}

/// `<calc-sum>`: products joined by `+` and `-`, left to right.
fn sum<'i>(input: &mut Parser<'i>) -> Result<Expression, ParseError<()>> {
    let mut left = product(input)?;
    while let Ok(operator) = input.try_parse(additive_operator) {
        let right = product(input)?;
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
fn product<'i>(input: &mut Parser<'i>) -> Result<Expression, ParseError<()>> {
    let mut left = value(input)?;
    while let Ok(operator) = input.try_parse(multiplicative_operator) {
        let right = value(input)?;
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
fn value<'i>(input: &mut Parser<'i>) -> Result<Expression, ParseError<()>> {
    if let Ok(nested) = input.try_parse(function) {
        return Ok(nested);
    }
    let token = input.next()?.clone();
    match token {
        Token::Number { value, .. } => Ok(Expression::Leaf(Value::Number(value))),
        Token::Percentage { unit_value, .. } => Ok(Expression::Leaf(Value::Percent(unit_value * 100.0))),
        Token::Dimension { value, ref unit, .. } => dimension_leaf(value, unit)
            .map(Expression::Leaf)
            .ok_or_else(|| ParseError::custom(())),
        Token::ParenthesisBlock => input.parse_nested_block(sum),
        _ => Err(ParseError::unexpected_token()),
    }
}

#[cfg(test)]
#[path = "tests/calc/mod.rs"]
mod tests;
