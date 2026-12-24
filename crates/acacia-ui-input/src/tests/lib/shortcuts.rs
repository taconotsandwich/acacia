// -----------------------------------------------------------------------
// `aria-keyshortcuts` is a label only; arrow and Tab focus navigation
// route through `UI/Navigate`.
// -----------------------------------------------------------------------

#[test]
pub(crate) fn aria_keyshortcuts_is_a_label_only() {
    crate::test_support::aria_keyshortcuts_is_a_label_only();
}

#[test]
fn aria_keyshortcuts_never_fires_commands_for_bare_or_modified_keys() {
    let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
button { width: 60px; height: 40px; }
</style></head><body>
<button id="save" command="--save" aria-keyshortcuts="Control+S Meta+S"></button>
<button id="slash" command="--slash" aria-keyshortcuts="/"></button>
<button id="quit" command="--quit" aria-keyshortcuts="Escape"></button>
</body></html>"#;
    let (mut world, _canvas) = navigation_world(html);

    for held in [
        &["ControlLeft", "KeyS"][..],
        &["SuperLeft", "KeyS"][..],
        &["Slash"][..],
        &["Escape"][..],
    ] {
        hold_keys(&mut world, held);
        assert!(
            commands(&world).is_empty(),
            "pressing {held:?} must not fire aria-keyshortcuts commands"
        );
        hold_keys(&mut world, &[]);
    }
}

#[test]
fn tab_and_arrows_both_route_through_ui_navigate() {
    let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 300px; height: 100px; display: flex; }
button { width: 80px; height: 40px; }
</style></head><body><button id="a"></button><button id="b"></button><button id="c"></button></body></html>"#;
    let (mut world, canvas) = navigation_world(html);
    let a = node_index(&world, canvas, "#a");
    let b = node_index(&world, canvas, "#b");
    let c = node_index(&world, canvas, "#c");

    // Default UI/Navigate map binds both Tab and Arrows.
    hold_keys(&mut world, &["Tab"]);
    assert_eq!(focused(&world, canvas), Some(a));
    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["Tab"]);
    assert_eq!(focused(&world, canvas), Some(b));
    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["ShiftLeft", "Tab"]);
    assert_eq!(focused(&world, canvas), Some(a));
    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["ArrowRight"]);
    assert_eq!(focused(&world, canvas), Some(b));
    hold_keys(&mut world, &[]);

    // Rebinding UI/Navigate's Tab binding to F6 proves Tab routes through UI/Navigate.
    {
        let mut input = world.resource_mut::<acacia_input::Input>();
let input = acacia_input::engine::InputState::of_mut(&mut input);
        let nav_id = input.action_maps.action_id("UI/Navigate").expect("UI/Navigate exists");
        let bindings = input
            .action_maps
            .maps
            .get_mut("UI")
            .unwrap()
            .bindings
            .get_mut(&nav_id)
            .unwrap();
        for binding in bindings.iter_mut() {
            if let acacia_input::mapping::BindingSource::Simple { path } = &mut binding.source
                && path == "Keyboard/Tab"
            {
                *path = "Keyboard/F6".to_owned();
            }
        }
    }

    hold_keys(&mut world, &["Tab"]);
    assert_eq!(
        focused(&world, canvas),
        Some(b),
        "Tab no longer navigates once removed from UI/Navigate"
    );
    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["F6"]);
    assert_eq!(
        focused(&world, canvas),
        Some(c),
        "rebound UI/Navigate sequential key advances focus"
    );
    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["ShiftLeft", "F6"]);
    assert_eq!(
        focused(&world, canvas),
        Some(b),
        "Shift + rebound UI/Navigate sequential key moves focus backward"
    );
}
