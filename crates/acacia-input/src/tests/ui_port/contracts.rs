use super::FeedBuilder;
use crate::InputResource;
use crate::context::SystemContextRole;
use acacia_input_core::window_feed::{
    FeedPointer, FeedPointerButton, FeedPointerKind, FeedPointerSample, FeedPointerTransition, WindowFramesFeed,
};
use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputPort, UIWindowReport};

#[test]
fn pointer_edges_use_logical_positions_and_displacements() {
    let mut frame = FeedBuilder::default().finish();
    frame.scale_factor = 2.0;
    let end = FeedPointerSample {
        position: [10.0, 14.0],
        buttons_mask: 1,
        ..Default::default()
    };
    frame.pointers.push(FeedPointer {
        id: 1,
        kind: FeedPointerKind::Mouse,
        frame_start: FeedPointerSample {
            position: [4.0, 8.0],
            ..Default::default()
        },
        transitions: vec![FeedPointerTransition {
            sequence: 0,
            button: FeedPointerButton::Left,
            pressed: true,
            canceled: false,
            sample: end,
        }],
        sample: end,
        wheels: Vec::new(),
    });
    let mut feed = WindowFramesFeed::default();
    feed.windows.push(frame);
    let mut port = UIInputPort::default();
    InputResource::new().sync_ui_port(Some(&feed), &mut port);
    let window = &port.frames[0];
    assert_eq!(window.start.all[0].position, [2.0, 4.0]);
    let edge = &window.pointer_steps[0].all[0];
    assert_eq!(edge.position, [5.0, 7.0]);
    assert_eq!(edge.delta, [3.0, 3.0]);
}

fn modal_windows(input: &InputResource) -> Vec<u64> {
    let mut windows = input
        .primary()
        .context_stack
        .iter()
        .filter_map(|context| match context.system_role {
            Some(SystemContextRole::UIModal { window }) => Some(window),
            _ => None,
        })
        .collect::<Vec<_>>();
    windows.sort_unstable();
    windows
}

#[test]
fn modal_claim_removal_is_scoped_to_its_window() {
    let mut input = InputResource::new();
    input.enable_ui_actions();
    let mut reports = [1, 2].map(|window| UIWindowReport {
        window,
        modal_active: true,
        ..Default::default()
    });
    input.apply_ui_reports(&reports);
    assert_eq!(modal_windows(&input), [1, 2]);
    reports[0].modal_active = false;
    input.apply_ui_reports(&reports);
    assert_eq!(modal_windows(&input), [2]);
}

#[test]
fn enter_and_space_each_activate_with_action_maps_enabled() {
    for key in ["Enter", "Space"] {
        let mut input = InputResource::new();
        input.enable_ui_actions();
        let mut feed = WindowFramesFeed::default();
        let mut keys = FeedBuilder::default();
        keys.key(key, true);
        feed.windows.push(keys.finish());
        let mut port = UIInputPort::default();
        input.sync_ui_port(Some(&feed), &mut port);
        assert_eq!(port.frames[0].key_steps.len(), 1, "{key}");
        assert!(port.frames[0].key_steps[0].submit_activate, "{key}");
    }
}

#[test]
fn custom_scheme_device_kind_comes_from_its_required_layout() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.schemes.Arcade]
default = true
requires = ["Gamepad"]
[input.schemes.Desktop]
requires = ["Keyboard", "Mouse"]
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    let mut port = UIInputPort::default();
    for (scheme, kind) in [
        ("Arcade", UIInputDeviceKind::Gamepad),
        ("Desktop", UIInputDeviceKind::KeyboardMouse),
    ] {
        input.set_scheme(input.primary_user(), scheme).unwrap();
        input.sync_ui_port(None, &mut port);
        assert_eq!(port.active_device_kind(), kind, "{scheme}");
    }
}
