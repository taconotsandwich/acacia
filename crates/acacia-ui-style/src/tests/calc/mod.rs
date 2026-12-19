use super::*;
/// The tree `css` parses to, when the whole of `css` is one math function.
fn expression(css: &str) -> Option<Expression> {
    let mut parser = Parser::new(css);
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
            Box::new(Expression::Product(leaf(Value::Px(2.0)), leaf(Value::Number(3.0))))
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
fn a_product_multiplies_the_types_of_its_operands() {
    assert_eq!(value("calc(4px * 2)"), Ok(Value::Px(8.0)));
    assert_eq!(value("calc(2 * 4px)"), Ok(Value::Px(8.0)));
    assert_eq!(
        value("calc(2px * 3px)"),
        Err(MathError::Dimension),
        "a length squared is no type a whole value has"
    );
    assert_eq!(
        value("calc(2px * 3px / 1px)"),
        Ok(Value::Px(6.0)),
        "only the whole expression must come out as one simple type"
    );
}

#[test]
fn a_quotient_divides_the_types_of_its_operands() {
    assert_eq!(value("calc(10px / 2)"), Ok(Value::Px(5.0)));
    assert_eq!(
        value("calc(10px / 2px)"),
        Ok(Value::Number(5.0)),
        "a length over a length is a number"
    );
    assert_eq!(value("calc(90deg / 45deg)"), Ok(Value::Number(2.0)));
    assert_eq!(value("calc(1s / 500ms)"), Ok(Value::Number(2.0)));
    assert_eq!(value("calc(50% / 25%)"), Ok(Value::Number(2.0)));
    assert_eq!(value("calc(10px * 10px / 5px)"), Ok(Value::Px(20.0)));
    assert_eq!(value("calc(1px * 4 / 2px * 3deg)"), Ok(Value::Deg(6.0)));
    assert_eq!(
        value("calc(10 / 2px)"),
        Err(MathError::Dimension),
        "a length to the minus first power is no type a whole value has"
    );
    assert_eq!(value("calc(10px / 2px + 1px)"), Err(MathError::Dimension));
    assert_eq!(value("calc(10px / 0px)"), Err(MathError::DivideByZero));
}

#[test]
fn a_percentage_is_its_own_type_where_nothing_resolves_it() {
    assert_eq!(value("calc(50% * 2px / 1px)"), Ok(Value::Percent(100.0)));
    assert_eq!(
        value("calc(50% * 2px)"),
        Err(MathError::Dimension),
        "a percentage times a length is neither until a percentage is a length"
    );
}

/// The `<length-percentage>` the math function `css` writes.
fn length(css: &str) -> Result<LengthResult, ()> {
    parse_length(&mut Parser::new(css))
}

/// The pixels the `<length-percentage>` `css` writes takes of `basis`.
fn length_at(css: &str, basis: f32) -> f32 {
    match length(css).unwrap_or_else(|()| panic!("{css} must be a length")) {
        LengthResult::Px(px) => px,
        LengthResult::Percent(pct) => basis * pct / 100.0,
        LengthResult::Mixed(calc) => calc.evaluate(basis),
    }
}

#[test]
fn a_length_may_pass_through_any_type_on_the_way() {
    assert_eq!(length("calc(10px * 10px / 5px)"), Ok(LengthResult::Px(20.0)));
    assert_eq!(length("calc(10px / 2px * 3px)"), Ok(LengthResult::Px(15.0)));
    assert_eq!(length("calc(1px * 2deg / 1deg)"), Ok(LengthResult::Px(2.0)));
    assert_eq!(length("calc(100% / 4)"), Ok(LengthResult::Percent(25.0)));
    assert_eq!(length("calc(50% * 2)"), Ok(LengthResult::Percent(100.0)));
    assert_eq!(length("min(50%, 20%)"), Ok(LengthResult::Percent(20.0)));
    assert_eq!(length("clamp(10%, 50%, 20%)"), Ok(LengthResult::Percent(20.0)));
    assert_eq!(length("calc(10px / 2px)"), Err(()), "a number is not a length");
    assert_eq!(length("calc(10px * 10px)"), Err(()));
    assert_eq!(length("calc(10px / 0)"), Err(()));
    assert_eq!(length("calc(10px / (1px - 1px))"), Err(()));
}

#[test]
fn a_percentage_is_the_length_it_resolves_against_in_a_length() {
    assert_eq!(length_at("calc(50% * 2px / 1px)", 200.0), 200.0);
    assert_eq!(length_at("calc(10px * 10px / 50%)", 200.0), 1.0);
    assert_eq!(
        length_at("calc(10px * 10px * 10px / (50% * 2px))", 100.0),
        10.0,
        "a divisor that is a product stays one operand"
    );
    assert_eq!(length_at("calc(100% - 20px)", 200.0), 180.0);
    assert_eq!(length_at("calc((100% - 20px) / 2)", 200.0), 90.0);
    assert_eq!(
        length("calc(50% / 1px)"),
        Err(()),
        "a percentage over a length is a number"
    );
    assert_eq!(length("calc(50% * 1deg)"), Err(()));
}

#[test]
fn a_length_that_waits_for_its_basis_writes_itself_back_as_written() {
    for css in [
        "calc(50% * 2px / 1px)",
        "calc(10px * 10px * 10px / (50% * 2px))",
        "calc(100% / (1 + 50% / 1px))",
        "calc(50% * 1s / 2s + 3px)",
    ] {
        let Ok(LengthResult::Mixed(calc)) = length(css) else {
            panic!("{css} waits for a percentage basis");
        };
        assert_eq!(calc.format_css(), css);
        let mut reread = Parser::new(css);
        assert_eq!(
            parse_length(&mut reread),
            Ok(LengthResult::Mixed(calc)),
            "{css} reads back as the same expression"
        );
    }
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
    assert_eq!(value("calc(3e38px * 10 - 3e38px * 10)"), Err(MathError::NotFinite));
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
    assert_eq!(value("calc(min(4px, 2px) + max(1px, 3px) * 2)"), Ok(Value::Px(8.0)));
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
    assert!(parses("calc(10px*2)"), "`*` and `/` need no whitespace around them");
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
    assert!(!parses("calc(10bogus + 1px)"));
    assert!(
        !parses("calc(1gon)"),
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
    assert!(parses("CALC(1px + 1px)"), "function names are ASCII case insensitive");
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

/// The `<length-percentage>` an inset property's `css` writes, where an
/// `anchor()` may stand for a length.
fn inset_length(css: &str) -> Result<LengthResult, ()> {
    let mut parser = Parser::new(css);
    let result = parse_anchored_length(&mut parser)?;
    parser.is_exhausted().then_some(result).ok_or(())
}

/// The interned tree `css` is an inset length that reads an anchor.
fn anchored(css: &str) -> CalcId {
    match inset_length(css) {
        Ok(LengthResult::Mixed(calc)) => calc,
        other => panic!("{css} must wait for its anchor, got {other:?}"),
    }
}

#[test]
fn an_anchor_function_is_a_length_only_where_an_inset_reads_one() {
    assert!(
        inset_length("anchor(--a right)").is_ok(),
        "an inset reads anchor() on its own"
    );
    assert!(inset_length("calc(anchor(--a center) - 6px)").is_ok());
    assert_eq!(
        length("anchor(--a right)"),
        Err(()),
        "any other length refuses anchor()"
    );
    assert_eq!(length("calc(anchor(--a right) + 1px)"), Err(()));
    assert!(!parses("anchor(--a right)"), "anchor() is no math function of its own");
    assert_eq!(
        inset_length("calc(100% - 20px)"),
        length("calc(100% - 20px)"),
        "math with no anchor in it reads the same in an inset"
    );
}

#[test]
fn an_anchor_function_writes_itself_back_as_written() {
    for css in [
        "anchor(--a right)",
        "anchor(right)",
        "anchor(--a inside)",
        "anchor(--a outside)",
        "anchor(--a self-start)",
        "anchor(--a self-end)",
        "anchor(--a start)",
        "anchor(--a end)",
        "anchor(--a center)",
        "anchor(--a 25%)",
        "anchor(--a top, 10px)",
        "anchor(--a top, 0)",
        "anchor(--a top, 50%)",
        "anchor(--a top, calc(10% + 4px))",
        "anchor(--a top, anchor(--b bottom, 2px))",
        "calc(anchor(--a center) - 6px)",
        "min(anchor(--a left), 100px)",
        "clamp(0px, anchor(--a right), 100%)",
    ] {
        let calc = anchored(css);
        let expected = css.replace(", 0)", ", 0px)");
        assert_eq!(calc.format_css(), expected);
        assert_eq!(anchored(&expected), calc, "{css} reads back as the same expression");
    }
}

#[test]
fn an_anchor_name_and_side_may_come_in_either_order() {
    assert_eq!(anchored("anchor(right --a)"), anchored("anchor(--a right)"));
    assert_eq!(
        anchored("anchor(--a calc(20% + 5%))"),
        anchored("anchor(--a 25%)"),
        "a math function may write the percentage side"
    );
    assert_eq!(
        anchored("ANCHOR(--a RIGHT)"),
        anchored("anchor(--a right)"),
        "the function and its keywords are ASCII case insensitive"
    );
}

#[test]
fn an_anchor_function_needs_a_side_and_at_most_one_name() {
    for css in [
        "anchor()",
        "anchor(--a)",
        "anchor(a right)",
        "anchor(--a middle)",
        "anchor(--a --b right)",
        "anchor(--a right left)",
        "anchor(--a right,)",
        "anchor(--a right, 10deg)",
        "anchor(--a right, 1)",
        "anchor(--a right, 1px 2px)",
        "anchor(--a right, 10px + 2px)",
        "calc(anchor(--a right) * 2px)",
        "calc(anchor(--a right) + 5)",
    ] {
        assert_eq!(inset_length(css), Err(()), "{css} is no inset length");
    }
}

#[test]
fn an_anchor_function_is_what_layout_measures_its_anchor_at() {
    let calc = anchored("calc(anchor(--opener center) - 6px)");
    let mut asked = Vec::new();
    let length = calc.evaluate_anchored(200.0, &mut |name, side| {
        asked.push((name.map(str::to_owned), side));
        Some(100.0)
    });
    assert_eq!(length, Some(94.0));
    assert_eq!(asked, vec![(Some(String::from("--opener")), AnchorSide::Center)]);

    let mut sides = Vec::new();
    anchored("anchor(25%)").evaluate_anchored(200.0, &mut |name, side| {
        sides.push((name.is_none(), side));
        None
    });
    assert_eq!(
        sides,
        vec![(true, AnchorSide::Percent(25.0))],
        "no name asks for the default anchor"
    );
}

#[test]
fn an_anchor_that_measures_nothing_is_its_fallback() {
    let nothing = &mut |_: Option<&str>, _: AnchorSide| None;
    assert_eq!(
        anchored("anchor(--a top, 10px)").evaluate_anchored(200.0, nothing),
        Some(10.0)
    );
    assert_eq!(
        anchored("anchor(--a top, calc(10% + 4px))").evaluate_anchored(200.0, nothing),
        Some(24.0),
        "a percentage in the fallback reads the inset's own basis"
    );
    assert_eq!(
        anchored("anchor(--a top, anchor(--b bottom, 2px))")
            .evaluate_anchored(200.0, &mut |name, _| (name == Some("--b")).then_some(7.0)),
        Some(7.0),
        "a fallback may measure another anchor"
    );
    assert_eq!(
        anchored("calc(anchor(--a top, 10px) + 1px)").evaluate_anchored(200.0, &mut |_, _| Some(30.0)),
        Some(31.0),
        "an anchor that measures something is not its fallback"
    );
}

#[test]
fn an_anchor_that_measures_nothing_without_a_fallback_invalidates_the_declaration() {
    let nothing = &mut |_: Option<&str>, _: AnchorSide| None;
    assert_eq!(anchored("anchor(--a top)").evaluate_anchored(200.0, nothing), None);
    assert_eq!(
        anchored("calc(anchor(--a top) + 10px)").evaluate_anchored(200.0, nothing),
        None,
        "the whole expression goes with it"
    );
    assert_eq!(
        anchored("max(anchor(--a top), anchor(--b top, 5px))")
            .evaluate_anchored(200.0, &mut |name, _| (name == Some("--b")).then_some(9.0)),
        None
    );
    assert_eq!(
        anchored("anchor(--a top)").evaluate(200.0),
        0.0,
        "read with no anchor at all, it is no length"
    );
}

#[test]
fn math_with_no_anchor_measures_as_it_evaluates() {
    let Ok(LengthResult::Mixed(calc)) = length("calc(100% - 20px)") else {
        panic!("calc(100% - 20px) waits for its basis");
    };
    assert_eq!(
        calc.evaluate_anchored(200.0, &mut |_, _| panic!("no anchor() to measure")),
        Some(calc.evaluate(200.0))
    );
}

#[test]
fn an_anchor_has_no_value_before_layout() {
    let mut parser = Parser::new("calc(anchor(--a right) + 1px)");
    let tree = function(&mut parser, Anchors::Allowed).expect("an inset reads this expression");
    assert_eq!(tree.evaluate(), Err(MathError::Anchored));
}
