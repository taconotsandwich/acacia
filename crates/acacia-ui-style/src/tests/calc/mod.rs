use super::*;
use cssparser::ParserInput;

/// The tree `css` parses to, when the whole of `css` is one math function.
fn expression(css: &str) -> Option<Expression> {
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    let expression = parse_expression(&mut parser).ok()?;
    parser.is_exhausted().then_some(expression)
}

/// Whether `css` is one whole math function.
fn parses(css: &str) -> bool {
    expression(css).is_some()
}

fn tree(css: &str) -> Expression {
    expression(css).unwrap_or_else(|| panic!("{css} must parse as a math function"))
}

/// The value of the math function `css` writes, or why it has none.
fn value(css: &str) -> Result<Value, MathError> {
    tree(css).evaluate()
}

fn leaf(value: Value) -> Box<Expression> {
    Box::new(Expression::Leaf(value))
}

#[test]
fn a_calculation_parses_to_a_tree_that_says_what_binds_to_what() {
    assert_eq!(
        tree("calc(1px + 2px * 3)"),
        Expression::Sum(
            leaf(Value::Px(1.0)),
            Box::new(Expression::Product(
                leaf(Value::Px(2.0)),
                leaf(Value::Number(3.0))
            ))
        ),
        "`*` binds tighter than `+`, so the product is the right hand term"
    );
    assert_eq!(
        tree("calc((1px + 2px) * 3)"),
        Expression::Product(
            Box::new(Expression::Sum(leaf(Value::Px(1.0)), leaf(Value::Px(2.0)))),
            leaf(Value::Number(3.0))
        ),
        "parentheses group a sum into one factor"
    );
}

#[test]
fn arithmetic_follows_the_tree() {
    assert_eq!(value("calc(10px + 5px)"), Ok(Value::Px(15.0)));
    assert_eq!(value("calc(10px - 5px)"), Ok(Value::Px(5.0)));
    assert_eq!(value("calc(1px + 2px * 3)"), Ok(Value::Px(7.0)));
    assert_eq!(value("calc((1px + 2px) * 3)"), Ok(Value::Px(9.0)));
    assert_eq!(value("calc(10px / 4)"), Ok(Value::Px(2.5)));
    assert_eq!(value("calc(2 * 3)"), Ok(Value::Number(6.0)));
}

#[test]
fn subtraction_is_read_left_to_right() {
    assert_eq!(
        value("calc(10px - 4px - 3px)"),
        Ok(Value::Px(3.0)),
        "`-` is left associative: (10 - 4) - 3, not 10 - (4 - 3)"
    );
}

#[test]
fn a_percentage_calculation_stays_a_percentage() {
    assert_eq!(value("calc(50% / 2)"), Ok(Value::Percent(25.0)));
    assert_eq!(value("calc(100% - 30%)"), Ok(Value::Percent(70.0)));
}

#[test]
fn terms_of_different_dimensions_have_no_sum() {
    assert_eq!(value("calc(10px + 5)"), Err(MathError::Dimension));
    assert_eq!(
        value("calc(100% - 20px)"),
        Err(MathError::Dimension),
        "a length and a percentage resolve against different things, and no \
         computed value here holds both"
    );
}

#[test]
fn multiplication_scales_by_a_number_only() {
    assert_eq!(value("calc(4px * 2)"), Ok(Value::Px(8.0)));
    assert_eq!(value("calc(2 * 4px)"), Ok(Value::Px(8.0)));
    assert_eq!(
        value("calc(2px * 3px)"),
        Err(MathError::Dimension),
        "there is no area in CSS"
    );
}

#[test]
fn division_divides_by_a_number_only() {
    assert_eq!(value("calc(10px / 2)"), Ok(Value::Px(5.0)));
    assert_eq!(value("calc(10 / 2px)"), Err(MathError::Dimension));
    assert_eq!(value("calc(10px / 2px)"), Err(MathError::Dimension));
}

#[test]
fn a_division_by_zero_has_no_value() {
    assert_eq!(value("calc(10px / 0)"), Err(MathError::DivideByZero));
    assert_eq!(value("calc(10px / -0)"), Err(MathError::DivideByZero));
    assert_eq!(
        value("calc(10px / (2 - 2))"),
        Err(MathError::DivideByZero),
        "the divisor is whatever it evaluates to, not what it was written as"
    );
}

#[test]
fn a_result_that_is_not_finite_has_no_value() {
    assert_eq!(
        value("calc(3e38px * 10)"),
        Err(MathError::NotFinite),
        "an overflow is caught at the node that overflows"
    );
    assert_eq!(
        value("calc(3e38px * 10 - 3e38px * 10)"),
        Err(MathError::NotFinite)
    );
}

#[test]
fn minimum_and_maximum_take_the_extreme_argument() {
    assert_eq!(value("min(10px, 4px, 7px)"), Ok(Value::Px(4.0)));
    assert_eq!(value("max(10px, 4px, 7px)"), Ok(Value::Px(10.0)));
    assert_eq!(value("min(4px)"), Ok(Value::Px(4.0)));
}

#[test]
fn clamp_takes_the_middle_of_its_three_arguments() {
    assert_eq!(value("clamp(1px, 5px, 3px)"), Ok(Value::Px(3.0)));
    assert_eq!(value("clamp(4px, 2px, 9px)"), Ok(Value::Px(4.0)));
    assert_eq!(value("clamp(1px, 2px, 9px)"), Ok(Value::Px(2.0)));
    assert_eq!(
        value("clamp(6px, 2px, 3px)"),
        Ok(Value::Px(6.0)),
        "the lower bound wins when the bounds cross"
    );
}

#[test]
fn clamp_takes_exactly_three_arguments() {
    assert!(!parses("clamp(1px, 2px)"));
    assert!(!parses("clamp(1px, 2px, 3px, 4px)"));
}

#[test]
fn the_arguments_of_one_function_share_a_dimension() {
    assert_eq!(value("min(10px, 5%)"), Err(MathError::Dimension));
    assert_eq!(value("max(10px, 5)"), Err(MathError::Dimension));
    assert_eq!(value("clamp(1px, 2px, 50%)"), Err(MathError::Dimension));
}

#[test]
fn math_functions_nest_as_terms() {
    assert_eq!(
        value("calc(min(4px, 2px) + max(1px, 3px) * 2)"),
        Ok(Value::Px(8.0))
    );
    assert_eq!(value("calc(calc(1px + 1px) * 3)"), Ok(Value::Px(6.0)));
    assert_eq!(value("min(calc(2px * 3), 4px)"), Ok(Value::Px(4.0)));
}

#[test]
fn whitespace_is_part_of_the_plus_and_minus_operators() {
    assert!(parses("calc(10px - 5px)"));
    assert!(
        !parses("calc(10px -5px)"),
        "the tokenizer reads `-5px` as one length, leaving two values in a row"
    );
    assert!(!parses("calc(10px- 5px)"));
    assert!(!parses("calc(10px+5px)"));
    assert!(
        parses("calc(10px*2)"),
        "`*` and `/` need no whitespace around them"
    );
    assert_eq!(
        value("calc(10px - -5px)"),
        Ok(Value::Px(15.0)),
        "a negative term is still one term"
    );
}

#[test]
fn a_unitless_zero_is_a_number_inside_a_math_function() {
    assert_eq!(
        value("calc(0 + 10px)"),
        Err(MathError::Dimension),
        "the length shortcut for `0` stops at the edge of a math function"
    );
    assert_eq!(value("calc(0px + 10px)"), Ok(Value::Px(10.0)));
}

#[test]
fn a_unit_the_engine_does_not_have_is_no_value() {
    assert!(!parses("calc(10q + 1px)"));
    assert!(
        !parses("calc(1grad)"),
        "an angle unit this engine has no reading for is no angle here either"
    );
    assert!(
        !parses("calc(10em + 1px)"),
        "an element-dependent unit is worth pixels before math reads it, so \
         math itself never meets one"
    );
}

#[test]
fn only_the_four_math_functions_are_math() {
    assert!(!parses("mod(10px, 3px)"));
    assert!(!parses("var(--x)"));
    assert!(!parses("10px"));
    assert!(
        parses("CALC(1px + 1px)"),
        "function names are ASCII case insensitive"
    );
}

#[test]
fn an_empty_or_unfinished_function_is_no_value() {
    assert!(!parses("calc()"));
    assert!(!parses("min()"));
    assert!(!parses("calc(1px +)"));
    assert!(!parses("calc(1px 2px)"));
}

/// A `var()` is substituted before any value is read, so one still written
/// here stood for nothing. The math function has no value at all rather than a
/// value with a hole where the reference was.
#[test]
fn a_reference_that_was_never_substituted_has_no_value() {
    assert!(!parses("calc(var(--gap) * 2)"));
    assert!(!parses("min(var(--gap), 4px)"));
}

#[test]
fn an_angle_and_a_time_are_dimensions_of_their_own() {
    assert_eq!(value("calc(1turn / 4)"), Ok(Value::Deg(90.0)));
    assert_eq!(value("calc(30deg + 60deg)"), Ok(Value::Deg(90.0)));
    assert_eq!(value("min(1s, 500ms)"), Ok(Value::Seconds(0.5)));
    assert_eq!(value("calc(250ms * 2)"), Ok(Value::Seconds(0.5)));
}

#[test]
fn dimensions_that_do_not_combine_have_no_value_whichever_they_are() {
    assert_eq!(value("calc(1deg + 1s)"), Err(MathError::Dimension));
    assert_eq!(value("calc(1s + 1px)"), Err(MathError::Dimension));
    assert_eq!(value("calc(90deg * 90deg)"), Err(MathError::Dimension));
    assert_eq!(value("calc(1px / 1s)"), Err(MathError::Dimension));
}
