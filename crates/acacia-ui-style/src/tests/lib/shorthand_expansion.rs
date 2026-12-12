// -----------------------------------------------------------------------
// Shorthand expansion tests
// -----------------------------------------------------------------------

#[test]
fn margin_shorthand_one_value() {
    let css = ".x { margin: 10px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(10.0));
}

#[test]
fn margin_shorthand_two_values() {
    let css = ".x { margin: 10px 20px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(20.0));
}

#[test]
fn margin_shorthand_three_values() {
    let css = ".x { margin: 10px 20px 30px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(30.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(20.0));
}

#[test]
fn margin_shorthand_four_values() {
    let css = ".x { margin: 10px 20px 30px 40px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(30.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(40.0));
}

#[test]
fn padding_shorthand_one_value() {
    let css = ".x { padding: 5px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(5.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(5.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(5.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(5.0));
}

#[test]
fn padding_shorthand_two_values() {
    let css = ".x { padding: 10px 20px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(20.0));
}

#[test]
fn padding_shorthand_three_values() {
    let css = ".x { padding: 10px 20px 30px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(30.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(20.0));
}

#[test]
fn padding_shorthand_four_values() {
    let css = ".x { padding: 10px 20px 30px 40px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(30.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(40.0));
}

#[test]
fn absolute_position_and_insets_resolve() {
    let css = ".x { position: absolute; left: 10px; top: 20%; right: auto; bottom: 0; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.position, Position::Absolute);
    assert_eq!(style.inset.left, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.inset.top, LengthPercentageAuto::Percent(20.0));
    assert_eq!(style.inset.right, LengthPercentageAuto::Auto);
    assert_eq!(style.inset.bottom, LengthPercentageAuto::Px(0.0));
}
