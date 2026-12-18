#[test]
fn tooltip_pseudo_element_layers_author_rules_over_ua_defaults() {
    let sheet = parse_stylesheet(
        r#"
        button::-acacia-tooltip { background-color: #112233; color: #ffdd00; }
        "#,
    )
    .unwrap();
    let dom = TestDom::single("button");
    let button_style = StyleResolver::resolve(
        &dom,
        0,
        None,
        std::slice::from_ref(&sheet),
        StyleContext::on(MediaEnvironment::default()),
    );
    let authored = StyleResolver::resolve_owned_box(
        &dom,
        0,
        crate::PseudoElement::Tooltip,
        true,
        &button_style,
        std::slice::from_ref(&sheet),
        StyleContext::on(MediaEnvironment::default()),
    );
    assert_eq!(authored.display, crate::Display::Block);
    assert!((authored.background_color.r - (0x11 as f32 / 255.0)).abs() < 1e-3);
    assert!((authored.color.r - 1.0).abs() < 1e-4);

    let default = StyleResolver::resolve_owned_box(
        &dom,
        0,
        crate::PseudoElement::Tooltip,
        true,
        &button_style,
        &[],
        StyleContext::on(MediaEnvironment::default()),
    );
    assert_eq!(default.display, crate::Display::Block);
    assert_eq!(default.pointer_events, crate::PointerEvents::None);
    assert_eq!(
        default.position_area,
        crate::PositionArea::Area {
            side: crate::PositionSide::Top,
            alignment: crate::PositionAlignment::Center,
        }
    );
}

#[test]
fn a_closed_owned_box_is_hidden_by_the_user_agent_sheet_and_an_author_rule_shows_it() {
    let dom = TestDom::single("button");
    let button_style = StyleResolver::resolve(
        &dom,
        0,
        None,
        &[],
        StyleContext::on(MediaEnvironment::default()),
    );
    let shown = parse_stylesheet("button::-acacia-tooltip { display: flex; }").unwrap();
    let resolve = |slot: crate::PseudoElement, open: bool, sheets: &[crate::Stylesheet]| {
        StyleResolver::resolve_owned_box(
            &dom,
            0,
            slot,
            open,
            &button_style,
            sheets,
            StyleContext::on(MediaEnvironment::default()),
        )
        .display
    };
    for (slot, up) in [
        (crate::PseudoElement::Tooltip, crate::Display::Block),
        (crate::PseudoElement::InputPicker, crate::Display::Flex),
    ] {
        assert_eq!(resolve(slot, true, &[]), up);
        assert_eq!(resolve(slot, false, &[]), crate::Display::None);
    }
    assert_eq!(resolve(crate::PseudoElement::Tooltip, false, std::slice::from_ref(&shown)), crate::Display::Flex);
}
