//! Typed math functions: `calc()`, `min()`, `max()`, and `clamp()`.
//!
//! A math function parses into an expression tree whose leaves carry the
//! dimension they were written with, and the tree is evaluated in that typed
//! form. Nothing here writes a partial result back out as CSS for something
//! else to read again: a `calc()` inside a `calc()` is one more node, not one
//! more string.
//!
//! Evaluation is where the dimensions are checked. A sum only adds terms of one
//! dimension, a product only scales by a number, and a quotient only divides by
//! one, so `calc(10px + 5)` and `calc(2px * 3px)` have no value at all. Neither
//! does a division by zero, nor an expression whose arithmetic leaves the
//! finite numbers: every node is checked as it is evaluated, so an overflow is
//! caught where it happens instead of being stored as an infinity.
//!
//! An angle and a time are dimensions here too, each normalized to the one
//! unit the engine keeps it in, so `calc(1turn / 4)` is a quarter turn and
//! `min(1s, 500ms)` is half a second. Mixing dimensions is refused the same
//! way as anywhere else: `calc(1deg + 1s)` has no value.
//!
//! A length and a percentage are two dimensions here, so `calc(100% - 20px)`
//! has no value either. A computed length in this engine is one number in one
//! unit, and there is nowhere to keep a sum whose two halves resolve against
//! different things; refusing it says so, where storing one half would quietly
//! lose the other.

use cssparser::{ParseError, Parser, Token};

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
            Self::Number(value)
            | Self::Px(value)
            | Self::Percent(value)
            | Self::Deg(value)
            | Self::Seconds(value) => value,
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
        self.scalar()
            .is_finite()
            .then_some(self)
            .ok_or(MathError::NotFinite)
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
pub(crate) fn parse<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Value, ()> {
    input.try_parse(|input| parse_expression(input)?.evaluate().map_err(|_| ()))
}

/// The expression tree of the math function written here, unevaluated. The
/// parser is left where it was unless a tree is returned.
pub(crate) fn parse_expression<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Expression, ()> {
    input
        .try_parse(function)
        .map_err(|_: ParseError<'i, ()>| ())
}

/// `calc()`, `min()`, `max()`, or `clamp()`, whichever is written here.
fn function<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Expression, ParseError<'i, ()>> {
    let location = input.current_source_location();
    let name = input.expect_function()?.clone();
    if name.eq_ignore_ascii_case("calc") {
        return input.parse_nested_block(sum);
    }
    if name.eq_ignore_ascii_case("min") {
        return folded(arguments(input)?, Expression::Minimum)
            .ok_or_else(|| location.new_custom_error(()));
    }
    if name.eq_ignore_ascii_case("max") {
        return folded(arguments(input)?, Expression::Maximum)
            .ok_or_else(|| location.new_custom_error(()));
    }
    if name.eq_ignore_ascii_case("clamp") {
        let [minimum, value, maximum] = <[Expression; 3]>::try_from(arguments(input)?)
            .map_err(|_| location.new_custom_error::<(), ()>(()))?;
        return Ok(Expression::Clamped {
            minimum: Box::new(minimum),
            value: Box::new(value),
            maximum: Box::new(maximum),
        });
    }
    Err(location.new_custom_error(()))
}

/// The comma-separated arguments of a math function, each a whole sum.
fn arguments<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<Expression>, ParseError<'i, ()>> {
    input.parse_nested_block(comma_separated_sums)
}

fn comma_separated_sums<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<Expression>, ParseError<'i, ()>> {
    input.parse_comma_separated(sum)
}

/// Fold arguments into left-nested binary nodes. `None` when there are none:
/// `min()` picks nothing from nothing.
fn folded(
    arguments: Vec<Expression>,
    node: fn(Box<Expression>, Box<Expression>) -> Expression,
) -> Option<Expression> {
    arguments
        .into_iter()
        .reduce(|left, right| node(Box::new(left), Box::new(right)))
}

/// `<calc-sum>`: products joined by `+` and `-`, left to right.
fn sum<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Expression, ParseError<'i, ()>> {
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
    if unit.eq_ignore_ascii_case("px") {
        return Some(Value::Px(value));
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
fn additive_operator<'i, 't>(input: &mut Parser<'i, 't>) -> Result<char, ParseError<'i, ()>> {
    let location = input.current_source_location();
    match input.next_including_whitespace()? {
        Token::WhiteSpace(_) => {}
        _ => return Err(location.new_custom_error(())),
    }
    let operator = match input.next_including_whitespace()? {
        Token::Delim(delimiter @ ('+' | '-')) => *delimiter,
        _ => return Err(location.new_custom_error(())),
    };
    match input.next_including_whitespace()? {
        Token::WhiteSpace(_) => Ok(operator),
        _ => Err(location.new_custom_error(())),
    }
}

/// `<calc-product>`: values joined by `*` and `/`, which bind tighter than `+`
/// and `-` and need no whitespace around them.
fn product<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Expression, ParseError<'i, ()>> {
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

fn multiplicative_operator<'i, 't>(input: &mut Parser<'i, 't>) -> Result<char, ParseError<'i, ()>> {
    let location = input.current_source_location();
    match input.next()? {
        Token::Delim(delimiter @ ('*' | '/')) => Ok(*delimiter),
        _ => Err(location.new_custom_error(())),
    }
}

/// `<calc-value>`: a leaf, a parenthesised sum, or a nested math function.
///
/// A unitless zero is a number here and nothing else. Outside a math function
/// `0` is also a length, but inside one that shortcut would make `calc(0 + 1px)`
/// mean two different things depending on which side the zero fell.
fn value<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Expression, ParseError<'i, ()>> {
    if let Ok(nested) = input.try_parse(function) {
        return Ok(nested);
    }
    let location = input.current_source_location();
    let token = input.next()?.clone();
    match token {
        Token::Number { value, .. } => Ok(Expression::Leaf(Value::Number(value))),
        Token::Percentage { unit_value, .. } => {
            Ok(Expression::Leaf(Value::Percent(unit_value * 100.0)))
        }
        Token::Dimension {
            value, ref unit, ..
        } => dimension_leaf(value, unit)
            .map(Expression::Leaf)
            .ok_or_else(|| location.new_custom_error(())),
        Token::ParenthesisBlock => input.parse_nested_block(sum),
        other => Err(location.new_unexpected_token_error(other)),
    }
}

#[cfg(test)]
#[path = "tests/calc/mod.rs"]
mod tests;
