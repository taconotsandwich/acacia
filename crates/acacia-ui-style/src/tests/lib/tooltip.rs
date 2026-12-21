#[test]
fn builtin_tooltip_and_picker_use_fixed_ua_defaults_and_refuse_author_hooks() {
    let (_, tooltip_diags) =
        parse_stylesheet_with_diagnostics("button::-acacia-tooltip { background-color: #112233; }");
    assert_eq!(tooltip_diags.len(), 1);
    let (_, picker_diags) = parse_stylesheet_with_diagnostics("input::-acacia-picker { padding: 3px; }");
    assert_eq!(picker_diags.len(), 1);

    let dom = TestDom::single("button");
    let button_style = StyleResolver::resolve(
        &dom,
        ent(0),
        None,
        &[],
        StyleContext::on(MediaEnvironment::default()),
    );
    let default = StyleResolver::resolve_builtin_tooltip(
        &dom,
        ent(0),
        true,
        &button_style,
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
    assert_eq!(
        StyleResolver::resolve_builtin_tooltip(
            &dom,
            ent(0),
            false,
            &button_style,
            StyleContext::on(MediaEnvironment::default()),
        )
        .display,
        crate::Display::None
    );
    assert_eq!(
        StyleResolver::resolve_builtin_picker(
            &dom,
            ent(0),
            true,
            &button_style,
            StyleContext::on(MediaEnvironment::default()),
        )
        .display,
        crate::Display::Flex
    );
    assert_eq!(
        StyleResolver::resolve_builtin_picker(
            &dom,
            ent(0),
            false,
            &button_style,
            StyleContext::on(MediaEnvironment::default()),
        )
        .display,
        crate::Display::None
    );
}
