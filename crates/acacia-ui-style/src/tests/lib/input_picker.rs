#[test]
fn an_input_picker_layers_author_rules_over_its_user_agent_box() {
    let sheet = parse_stylesheet(
        r#"
        input::-acacia-picker { background-color: #112233; padding: 3px; }
        "#,
    )
    .unwrap();
    let dom = TestDom::single("input");
    let input_style = StyleResolver::resolve(
        &dom,
        0,
        None,
        std::slice::from_ref(&sheet),
        StyleContext::on(MediaEnvironment::default()),
    );
    let resolve = |sheets: &[crate::Stylesheet]| {
        StyleResolver::resolve_owned_box(
            &dom,
            0,
            PseudoElement::InputPicker,
            true,
            &input_style,
            sheets,
            StyleContext::on(MediaEnvironment::default()),
        )
    };
    let authored = resolve(std::slice::from_ref(&sheet));
    assert!((authored.background_color.r - (0x11 as f32 / 255.0)).abs() < 1e-3);
    assert_eq!(authored.padding.top, LengthPercentage::Px(3.0));

    let default = resolve(&[]);
    assert_eq!(default.display, crate::Display::Flex);
    assert_eq!(default.padding.top, LengthPercentage::Px(8.0));
    assert!((default.background_color.r - 1.0).abs() < 1e-4, "a white box by default");
    assert_eq!(
        default.position_area,
        crate::PositionArea::Area {
            side: crate::PositionSide::Bottom,
            alignment: crate::PositionAlignment::Start,
        }
    );
}

#[test]
fn what_a_picker_holds_is_styled_by_the_user_agent_alone() {
    let area = TestDom::single("div").with_attribute("part", "area");
    let parent = ComputedStyle {
        color: acacia_core::Color::new(0.0, 0.0, 1.0, 1.0),
        ..ComputedStyle::default()
    };
    let style = StyleResolver::resolve_picker_part(&area, 0, &parent, StyleContext::on(MediaEnvironment::default()));
    assert_eq!(style.height, LengthPercentageAuto::Px(150.0));
    assert!((style.color.b - 1.0).abs() < 1e-5, "it inherits from the box around it");

    let placed = TestDom::single("div")
        .with_attribute("part", "area-thumb")
        .with_inline_style("left: 25%; top: 40%");
    let thumb = StyleResolver::resolve_picker_part(&placed, 0, &parent, StyleContext::on(MediaEnvironment::default()));
    assert_eq!(thumb.position, crate::Position::Absolute);
    assert_eq!(thumb.inset.left, LengthPercentageAuto::Percent(25.0));
    assert_eq!(thumb.width, LengthPercentageAuto::Px(12.0));

    let chosen = TestDom::single("div")
        .with_attribute("part", "day")
        .with_attribute("aria-selected", "true");
    let day = StyleResolver::resolve_picker_part(&chosen, 0, &parent, StyleContext::on(MediaEnvironment::default()));
    assert!((day.background_color.b - (0xed as f32 / 255.0)).abs() < 1e-3);
}

#[test]
fn the_picker_and_the_color_swatch_are_pseudo_elements_an_author_can_name() {
    let sheet = parse_stylesheet(
        r#"
        input::color-swatch { border-radius: 4px; }
        "#,
    )
    .unwrap();
    let swatch = StyleResolver::resolve_pseudo_element(
        &TestDom::single("input"),
        0,
        PseudoElement::ColorSwatch,
        PseudoState::empty(),
        &ComputedStyle::default(),
        std::slice::from_ref(&sheet),
        StyleContext::on(MediaEnvironment::default()),
    )
    .expect("::color-swatch must resolve");
    assert_eq!(swatch.border_radius.top_left, LengthPercentage::Px(4.0));
    assert_eq!(PseudoElement::InputPicker.css_name(), "::-acacia-picker");
    assert_eq!(PseudoElement::ColorSwatch.css_name(), "::color-swatch");
    assert!(PseudoElement::PARTS.contains(&PseudoElement::ColorSwatch));
    assert!(!PseudoElement::PARTS.contains(&PseudoElement::InputPicker));
}

#[test]
fn a_wide_color_keeps_what_srgb_cannot_hold() {
    let red = crate::parse_wide_color("#ff0000").unwrap();
    assert_eq!(red.alpha, 1.0);
    let p3 = red.display_p3();
    for (got, want) in p3.iter().zip([0.917_488, 0.200_287, 0.138_561]) {
        assert!((got - want).abs() < 1e-6, "sRGB red in display-p3: {p3:?}");
    }

    let wide = crate::parse_wide_color("color(display-p3 1 0 0 / 0.5)").unwrap();
    assert_eq!(wide.alpha, 0.5);
    let srgb = wide.srgb();
    assert!(srgb[0] > 1.0 && srgb[1] < 0.0, "outside sRGB, unclipped: {srgb:?}");
    let back = wide.display_p3();
    for (got, want) in back.iter().zip([1.0, 0.0, 0.0]) {
        assert!((got - want).abs() < 1e-12, "the round trip lands where it was: {back:?}");
    }

    let linear = crate::parse_wide_color("color(srgb-linear 0.5 0.5 0.5)").unwrap();
    assert_eq!(linear.linear_srgb, [0.5; 3]);
    let named = crate::parse_wide_color("  rebeccapurple ").unwrap();
    assert!((named.srgb()[0] - 0x66 as f64 / 255.0).abs() < 1e-6);
    let xyz = crate::parse_wide_color("color(xyz-d50 0.9642 1 0.8251)").unwrap();
    assert!(xyz.srgb().iter().all(|component| (component - 1.0).abs() < 1e-3), "D50 white is white");

    for text in ["", "nonsense", "currentcolor", "#ff0000 extra", "color(rec2100 1 0 0)"] {
        assert_eq!(crate::parse_wide_color(text), None, "{text:?} is no colour");
    }
}

#[test]
fn a_date_like_input_keeps_room_for_its_icon_and_a_time_picks_in_grids() {
    for input_type in ["date", "Month", "week", "time", "datetime-local"] {
        let dom = TestDom::single("input").with_attribute("type", input_type);
        let style = StyleResolver::resolve(&dom, 0, None, &[], StyleContext::on(MediaEnvironment::default()));
        assert_eq!(style.padding.right, LengthPercentage::Px(22.0), "{input_type}");
        assert_eq!(style.white_space, acacia_text::WhiteSpace::Pre, "{input_type}");
    }
    let text = TestDom::single("input").with_attribute("type", "text");
    let style = StyleResolver::resolve(&text, 0, None, &[], StyleContext::on(MediaEnvironment::default()));
    assert_ne!(style.padding.right, LengthPercentage::Px(22.0));

    let parent = ComputedStyle::default();
    let part = |name: &str| {
        let dom = TestDom::single("div").with_attribute("part", name);
        StyleResolver::resolve_picker_part(&dom, 0, &parent, StyleContext::on(MediaEnvironment::default()))
    };
    assert_eq!(part("time").display, crate::Display::Flex);
    for column in ["hours", "minutes", "seconds"] {
        assert_eq!(part(column).display, crate::Display::Grid, "{column}");
    }
    assert_ne!(part("hours").grid_template_columns, part("minutes").grid_template_columns);
    assert_eq!(part("minutes").grid_template_columns, part("seconds").grid_template_columns);
}

#[test]
fn a_file_input_button_layers_author_rules_over_its_user_agent_box() {
    let sheet = parse_stylesheet(
        r#"
        input { font-size: 20px; color: #0000ff; }
        input::file-selector-button { border-radius: 5px; color: #ff0000; }
        "#,
    )
    .unwrap();
    let dom = TestDom::single("input").with_attribute("type", "File");
    let input_style = StyleResolver::resolve(
        &dom,
        0,
        None,
        std::slice::from_ref(&sheet),
        StyleContext::on(MediaEnvironment::default()),
    );
    let resolve = |sheets: &[crate::Stylesheet]| {
        StyleResolver::resolve_owned_box(
            &dom,
            0,
            PseudoElement::FileSelectorButton,
            true,
            &input_style,
            sheets,
            StyleContext::on(MediaEnvironment::default()),
        )
    };
    let default = resolve(&[]);
    assert_eq!(default.padding.left, LengthPercentage::Px(7.0));
    assert_eq!(default.margin.right, crate::LengthPercentageAuto::Px(4.0));
    assert_eq!(default.border_width.top, LengthPercentage::Px(1.0));
    assert_eq!(default.border_radius.top_left, LengthPercentage::Px(2.0));
    assert_eq!(default.background_color.r, 239.0 / 255.0, "a browser's button grey");
    assert_eq!(default.font_size, 20.0, "the button's text is the input's font");
    assert_eq!(default.color, input_style.color, "and colour");

    let authored = resolve(std::slice::from_ref(&sheet));
    assert_eq!(authored.border_radius.top_left, LengthPercentage::Px(5.0));
    assert_eq!(authored.color.r, 1.0, "a rule styles the button's own text");
    assert_eq!(authored.padding.left, LengthPercentage::Px(7.0), "over the defaults");
    assert_eq!(PseudoElement::FileSelectorButton.css_name(), "::file-selector-button");
    assert!(!PseudoElement::PARTS.contains(&PseudoElement::FileSelectorButton));

    assert_eq!(input_style.padding.left, LengthPercentage::Px(0.0));
    assert_eq!(
        input_style.padding.top,
        LengthPercentage::Px(0.0),
        "a file input has no padding of its own, as in Chrome, because its button carries the border"
    );
    assert_eq!(input_style.border_width.top, LengthPercentage::Px(0.0));
    assert_eq!(input_style.background_color.a, 0.0);
    assert_eq!(input_style.white_space, acacia_text::WhiteSpace::Pre);
}
