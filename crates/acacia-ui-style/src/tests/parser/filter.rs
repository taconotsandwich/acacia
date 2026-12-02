// What a `filter` declaration says: the operations it names, the amounts each
// of them accepts, the ones they refuse, and how far the result reads.

/// The list `filter: <value>` states, or `None` where the grammar refuses the
/// value.
fn filter(value: &str) -> Option<FilterList> {
    match properties(&format!(".x {{ filter: {value}; }}")).pop() {
        Some(CssProperty::Filter(list)) => Some(list),
        _ => None,
    }
}

/// The operations `filter: <value>` states, for a value the grammar accepts.
fn filter_ops(value: &str) -> Vec<FilterOp> {
    filter(value)
        .unwrap_or_else(|| panic!("`filter: {value}` must parse"))
        .ops()
        .to_vec()
}

#[test]
fn a_filter_of_none_does_nothing_and_says_so() {
    let none = filter("none").expect("`none` is a filter value");

    assert!(none.is_none());
    assert_eq!(none, FilterList::NONE);
    assert!(FilterList::default().is_none());
    assert_eq!(none.ops(), [], "the list that does nothing holds nothing");
}

#[test]
fn a_filter_list_holds_its_functions_in_the_order_they_are_written() {
    // Order is the whole reason this is a list: each operation reads what the
    // one before it wrote, so a blurred greyscale is not a greyed blur.
    assert_eq!(
        filter_ops("blur(4px) grayscale(50%) brightness(2)"),
        [
            FilterOp::Blur(4.0),
            FilterOp::Grayscale(0.5),
            FilterOp::Brightness(2.0),
        ]
    );
    assert!(
        !filter("blur(1px)")
            .expect("one function is a list")
            .is_none(),
        "a list with an operation in it does something"
    );
}

#[test]
fn a_percentage_and_the_number_it_equals_are_the_same_amount() {
    // The multiplier is what is stored, so nothing downstream has to know
    // which of the two spellings the author reached for.
    for (percentage, number) in [
        ("brightness(150%)", "brightness(1.5)"),
        ("contrast(0%)", "contrast(0)"),
        ("saturate(220%)", "saturate(2.2)"),
        ("opacity(25%)", "opacity(.25)"),
    ] {
        assert_eq!(
            filter_ops(percentage),
            filter_ops(number),
            "`{percentage}` and `{number}` are the same filter"
        );
    }
}

#[test]
fn an_omitted_amount_is_the_operations_own_identity() {
    // CSS lets the argument go, and what it means then is the operation at
    // full strength -- not the operation doing nothing.
    assert_eq!(filter_ops("grayscale()"), [FilterOp::Grayscale(1.0)]);
    assert_eq!(filter_ops("opacity()"), [FilterOp::Opacity(1.0)]);
    assert_eq!(filter_ops("brightness()"), [FilterOp::Brightness(1.0)]);
    assert_eq!(filter_ops("contrast()"), [FilterOp::Contrast(1.0)]);
    assert_eq!(filter_ops("saturate()"), [FilterOp::Saturate(1.0)]);
    // A blur has no radius to be at full strength: blurring by nothing is what
    // an unstated radius means.
    assert_eq!(filter_ops("blur()"), [FilterOp::Blur(0.0)]);
}

#[test]
fn an_amount_no_stronger_than_the_whole_is_clamped_to_it() {
    // Draining more than all of the colour, or keeping more than all of the
    // alpha, is not an error in CSS: it is the whole of it.
    assert_eq!(filter_ops("grayscale(300%)"), [FilterOp::Grayscale(1.0)]);
    assert_eq!(filter_ops("opacity(4)"), [FilterOp::Opacity(1.0)]);
    // The open-ended ones are not clamped, because more than the source is a
    // value they have: an over-bright, over-saturated box is a real request.
    assert_eq!(filter_ops("brightness(3)"), [FilterOp::Brightness(3.0)]);
    assert_eq!(filter_ops("saturate(300%)"), [FilterOp::Saturate(3.0)]);
    assert_eq!(filter_ops("contrast(400%)"), [FilterOp::Contrast(4.0)]);
}

#[test]
fn a_filter_function_the_engine_does_not_implement_is_refused() {
    // Refusing drops the whole declaration with a diagnostic. Applying the
    // half that was understood would be worse: an author who asked for an
    // unsupported URL filter alongside a blur would silently get the blur alone.
    for refused in ["url(#sharpen)", "blur(4px) url(#sharpen)", ""] {
        assert!(
            filter(refused).is_none(),
            "`filter: {refused}` is not a filter this engine draws"
        );
    }

    assert_eq!(
        filter("hue-rotate(90deg) invert(100%) sepia(60%) hue-rotate() invert() sepia() hue-rotate(0)")
            .expect("CSS color filters parse")
            .ops(),
        &[
            FilterOp::HueRotate(crate::dimension::Angle::from_degrees(90.0).unwrap()),
            FilterOp::Invert(1.0),
            FilterOp::Sepia(0.6),
            FilterOp::HueRotate(crate::dimension::Angle::ZERO),
            FilterOp::Invert(1.0),
            FilterOp::Sepia(1.0),
            FilterOp::HueRotate(crate::dimension::Angle::ZERO),
        ]
    );
}

#[test]
fn an_amount_that_is_not_an_amount_is_refused() {
    for refused in [
        "blur(-4px)",
        "blur(50%)",
        "blur(4)",
        "brightness(-1)",
        "opacity(-20%)",
        "grayscale(50% 20%)",
        "saturate(2px)",
    ] {
        assert!(
            filter(refused).is_none(),
            "`filter: {refused}` states no amount this engine can apply"
        );
    }
}

#[test]
fn only_a_blur_or_a_shadow_reads_outside_the_boxes_it_filters() {
    // This is the one geometric fact a filter carries: a blurred or shadowed
    // subtree needs a surface bigger than the subtree, and everything else
    // fits in it.
    assert_eq!(filter("none").expect("`none` parses").reach(), 0.0);
    assert_eq!(
        filter("brightness(2) grayscale(1) saturate(0) contrast(4) opacity(.5)")
            .expect("the colour operations parse")
            .reach(),
        0.0,
        "a per-pixel operation reads the pixel it is at and no other"
    );

    let blurred = filter("blur(4px)").expect("`blur(4px)` parses");
    assert_eq!(
        blurred.reach(),
        12.0,
        "a Gaussian is spent by three standard deviations"
    );
    // Each operation reads what the one before it wrote, so a blur of a blur
    // reaches as far as both of them together rather than as far as the wider.
    assert_eq!(
        filter("blur(4px) blur(2px)")
            .expect("two blurs parse")
            .reach(),
        18.0,
        "one blur reads what the other spread"
    );
    // A shadow lands as far off as its longer offset, and its blur radius is
    // twice a deviation, so a 4px radius spreads three 2px deviations further.
    assert_eq!(
        filter("drop-shadow(2px -5px 4px)")
            .expect("`drop-shadow(2px -5px 4px)` parses")
            .reach(),
        11.0,
        "a shadow reaches its offset and its blur beyond it"
    );
}

const RED: Color = Color {
    r: 1.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

#[test]
fn a_drop_shadow_takes_its_colour_before_or_after_its_lengths() {
    let red = FilterOp::DropShadow(DropShadow {
        offset_x: 2.0,
        offset_y: 3.0,
        blur_radius: 4.0,
        color: ColorOrCurrent::Color(RED),
    });
    assert_eq!(filter_ops("drop-shadow(2px 3px 4px red)"), [red]);
    assert_eq!(filter_ops("drop-shadow(red 2px 3px 4px)"), [red]);
    assert_eq!(filter_ops("DROP-SHADOW(red 2px 3px 4px)"), [red]);
}

#[test]
fn a_drop_shadow_without_a_blur_or_colour_is_sharp_and_in_the_text_colour() {
    // CSS reads the omitted values as `box-shadow` does: no blur, and the
    // colour the element's text paints in.
    let sharp = FilterOp::DropShadow(DropShadow {
        offset_x: 2.0,
        offset_y: -3.0,
        blur_radius: 0.0,
        color: ColorOrCurrent::CurrentColor,
    });
    assert_eq!(filter_ops("drop-shadow(2px -3px)"), [sharp]);
    assert_eq!(filter_ops("drop-shadow(currentcolor 2px -3px)"), [sharp]);
    assert_eq!(filter_ops("drop-shadow(2px -3px 0)"), [sharp]);
}

#[test]
fn a_drop_shadow_is_a_step_of_the_list_like_any_other() {
    assert_eq!(
        inline_longhand("filter", "opacity(.5) drop-shadow(1px 1px 2px red) blur(3px)"),
        CssProperty::Filter(FilterList::new(vec![
            FilterOp::Opacity(0.5),
            FilterOp::DropShadow(DropShadow {
                offset_x: 1.0,
                offset_y: 1.0,
                blur_radius: 2.0,
                color: ColorOrCurrent::Color(RED),
            }),
            FilterOp::Blur(3.0),
        ]))
    );
}

#[test]
fn a_drop_shadow_with_what_box_shadow_alone_takes_is_refused() {
    // A filter's shadow has neither spread nor inset, and its blur is a
    // radius, which is never negative.
    for refused in [
        "drop-shadow()",
        "drop-shadow(2px)",
        "drop-shadow(red)",
        "drop-shadow(2px 2px -4px)",
        "drop-shadow(2px 2px 4px 4px)",
        "drop-shadow(inset 2px 2px)",
        "drop-shadow(red 2px 2px blue)",
        "drop-shadow(2px 50%)",
        "drop-shadow(2px 2px, 3px 3px)",
    ] {
        assert!(
            filter(refused).is_none(),
            "`filter: {refused}` is not a drop shadow"
        );
    }
}

#[test]
fn a_filter_is_read_the_same_way_however_it_reaches_the_engine() {
    // An authored sheet and a runtime override share one grammar, so a filter
    // set from code is the filter it would have been in CSS.
    assert_eq!(
        inline_longhand("filter", "blur(2px) saturate(150%)"),
        CssProperty::Filter(FilterList::new(vec![
            FilterOp::Blur(2.0),
            FilterOp::Saturate(1.5),
        ]))
    );
}

#[test]
fn backdrop_filters_share_the_typed_filter_grammar() {
    assert_eq!(
        inline_longhand("backdrop-filter", "blur(2px) brightness(200%) opacity(.5)"),
        CssProperty::BackdropFilter(FilterList::new(vec![
            FilterOp::Blur(2.0),
            FilterOp::Brightness(2.0),
            FilterOp::Opacity(0.5),
        ]))
    );
    assert_eq!(
        inline_longhand("backdrop-filter", "none"),
        CssProperty::BackdropFilter(FilterList::NONE)
    );
}
