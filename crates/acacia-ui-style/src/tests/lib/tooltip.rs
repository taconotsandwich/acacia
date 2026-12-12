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
