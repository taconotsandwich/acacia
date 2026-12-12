use super::*;
use acacia_ui_api::UiBindingId;
use acacia_ui_mount::UiBindingValue;

pub fn claimed_keys_reach_the_focused_element_without_ui_navigation() {
    for (key, shift) in [
        ("ArrowLeft", false),
        ("ArrowRight", false),
        ("ArrowUp", false),
        ("ArrowDown", false),
        ("Tab", false),
        ("Tab", true),
        ("Home", false),
        ("End", false),
        ("PageUp", false),
        ("PageDown", false),
        ("Enter", false),
        ("Space", false),
    ] {
        let (mut world, canvas) = navigation_world(PAGE);
        let target = node_index(&world, canvas, "#target");
        let scroll = node_index(&world, canvas, "#scroll");
        let element = self::canvas(&world, canvas).identify(target);
        let before_scroll = if matches!(key, "Home" | "PageUp") {
            [0.0, 20.0]
        } else {
            [0.0; 2]
        };
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
            acacia_ui_mount::systems::scroll::scroll_to(state, scroll, before_scroll);
        }
        let held = if shift { vec!["ShiftLeft", key] } else { vec![key] };
        hold_keys(&mut world, &held);
        assert_eq!(focused(&world, canvas), Some(target), "{key}, shift={shift}");
        assert_eq!(
            self::canvas(&world, canvas)
                .view()
                .live_node(scroll)
                .unwrap()
                .state()
                .scroll_offset,
            before_scroll,
            "{key}"
        );
        assert!(
            !frame_kinds(&world).contains(&(UiEventId::Command, UiEventPhase::End)),
            "{key}"
        );
        let frames = world.resource::<acacia_window::WindowInputFrames>();
        assert!(
            frames
                .get(PRIMARY_WINDOW_ID)
                .unwrap()
                .key_transitions()
                .iter()
                .any(|edge| edge.pressed && edge.control_path == format!("Keyboard/{key}")),
            "the focused consumer still receives {key}"
        );
    }
}

pub fn bound_key_claims_toggle_navigation() {
    let html = PAGE.replace("acacia-key-claims=\"*\"", "acacia-bind-key-claims=\"claim\"");
    let (mut world, canvas) = navigation_world(&html);
    let target = node_index(&world, canvas, "#target");
    let left = node_index(&world, canvas, "#left");
    for keys in ["*", "", "ArrowLeft", ""] {
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(canvas).unwrap();
            let element = state.identify(target);
            acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
            acacia_ui_mount::set_presentation_binding(
                state,
                UiBindingId::from_name("claim"),
                UiBindingValue::text(keys.to_owned()),
            )
            .unwrap();
        }
        tap_key(&mut world, &[], "ArrowLeft");
        assert_eq!(
            focused(&world, canvas),
            Some(if keys.is_empty() { left } else { target }),
            "claim={keys:?}"
        );
    }
}

pub(crate) const PAGE: &str = r#"<html><head><style>
html, body { margin: 0; width: 200px; height: 100px; }
#scroll { width: 200px; height: 100px; overflow-y: scroll; }
button { position: absolute; width: 30px; height: 20px; }
#target { left: 60px; top: 40px; }
#left { left: 0; top: 40px; }
#right { left: 120px; top: 40px; }
#up { left: 60px; top: 0; }
#down { left: 60px; top: 80px; }
#content { height: 400px; }
</style></head><body><div id="scroll"><button id="left"></button><button id="target" acacia-key-claims="*" command="--activate"></button><button id="right"></button><button id="up"></button><button id="down"></button><div id="content"></div></div></body></html>"#;
