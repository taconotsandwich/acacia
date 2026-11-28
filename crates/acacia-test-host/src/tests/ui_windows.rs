use super::*;
use acacia_input::injection::PendingInput;
use acacia_test::{TestWindow, UiTestItem, WindowTestAction};
use acacia_window::{WindowId, Windows};
use {
    acacia_ui_api::UiCollectionId,
    acacia_ui_mount::{UiCollectionRecord, UiSelectionKey},
};

fn perform(
    world: &mut World,
    aliases: &BTreeMap<String, NodeRef>,
    target: &UiTestTarget,
    action: UiTestAction,
    pending: &mut PendingInput,
) {
    for command in resolve(world, aliases, target, action).unwrap() {
        crate::input::queue(world, pending, &command).unwrap();
    }
    frame(world, pending);
}

fn frame(world: &mut World, pending: &mut PendingInput) {
    crate::input::report_frame(world, pending);
    pending.finish_frame();
    ui_frame_context_system(world);
    ui_input_system(world);
}

fn window_action(
    world: &mut World,
    pending: &mut PendingInput,
    window: impl Into<TestWindow>,
    action: WindowTestAction,
) {
    crate::input::queue(
        world,
        pending,
        &TestCommand::Window {
            window: window.into(),
            action,
            source: None,
        },
    )
    .unwrap();
}

fn two_windows() -> (World, BTreeMap<String, NodeRef>) {
    let (mut world, aliases) = fixture(1.0);
    let (mut other, other_aliases) = fixture(2.0);
    let other_canvas = other.lookup_by_id(other_aliases["Hud"].uuid()).unwrap();
    let mut document = other
        .resource_mut::<UiDocumentStore>()
        .remove(other_canvas)
        .unwrap();
    document.target_window = WindowId(7);
    let canvas = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(canvas, document);
    let mut windows = Windows::from_primary(world.resource::<WindowState>().clone());
    windows.insert(WindowState {
        id: WindowId(7),
        title: "Inspector".into(),
        width: 400,
        height: 400,
        scale_factor: 2.0,
        ..Default::default()
    });
    world.insert_resource(windows);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    (world, aliases)
}

#[test]
fn same_authored_id_in_two_windows_routes_using_the_destination_scale() {
    let (mut world, aliases) = two_windows();
    let target = UiTestTarget::window("Inspector", "choice");
    let mut pending = PendingInput::default();
    window_action(
        &mut world,
        &mut pending,
        "Inspector",
        WindowTestAction::Focus { focused: true },
    );
    perform(
        &mut world,
        &aliases,
        &target,
        UiTestAction::Click,
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &target,
        UiTestAction::ExpectChecked { value: true },
    )
    .unwrap();
    resolve(
        &world,
        &aliases,
        &UiTestTarget::window(0, "choice"),
        UiTestAction::ExpectChecked { value: false },
    )
    .unwrap();
    let frames = world.resource::<WindowInputFrames>();
    assert_eq!(
        frames.get(WindowId(7)).unwrap().cursor_position(),
        Some([48.0, 48.0])
    );
    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .is_none_or(|frame| frame.cursor_position().is_none())
    );
    assert!(pending.events().is_empty());
}

#[test]
fn window_focus_cancels_held_input_and_does_not_replay_it_on_refocus() {
    let (mut world, aliases) = two_windows();
    let target = UiTestTarget::window(7, "choice");
    let mut pending = PendingInput::default();
    perform(
        &mut world,
        &aliases,
        &target,
        UiTestAction::PointerDown,
        &mut pending,
    );
    window_action(
        &mut world,
        &mut pending,
        7,
        WindowTestAction::Focus { focused: false },
    );
    frame(&mut world, &mut pending);
    let frames = world.resource::<WindowInputFrames>();
    assert!(frames.get(WindowId(7)).unwrap().focus_lost());
    assert!(
        !frames
            .get(WindowId(7))
            .unwrap()
            .buttons()
            .contains(acacia_window::WindowMouseButton::Left)
    );
    drop(frames);
    window_action(
        &mut world,
        &mut pending,
        7,
        WindowTestAction::Focus { focused: true },
    );
    frame(&mut world, &mut pending);
    resolve(
        &world,
        &aliases,
        &target,
        UiTestAction::ExpectChecked { value: false },
    )
    .unwrap();
    perform(
        &mut world,
        &aliases,
        &target,
        UiTestAction::Click,
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &target,
        UiTestAction::ExpectChecked { value: true },
    )
    .unwrap();
}

#[test]
fn duplicate_window_titles_and_occluded_canvases_fail_instead_of_clicking_another_control() {
    let (mut world, aliases) = two_windows();
    world
        .resource_mut::<Windows>()
        .get_mut(WindowId(7))
        .unwrap()
        .title = "Acacia".into();
    assert!(
        resolve(
            &world,
            &aliases,
            &UiTestTarget::window("Acacia", "choice"),
            UiTestAction::Click
        )
        .unwrap_err()
        .message
        .contains("ambiguous")
    );
    let (mut overlay, overlay_aliases) = fixture(1.0);
    let canvas = overlay.lookup_by_id(overlay_aliases["Hud"].uuid()).unwrap();
    let document = overlay
        .resource_mut::<UiDocumentStore>()
        .remove(canvas)
        .unwrap();
    let entity = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, document);
    assert!(
        resolve(
            &world,
            &aliases,
            &UiTestTarget::fixture("Hud", "choice"),
            UiTestAction::Click
        )
        .unwrap_err()
        .message
        .contains("occluded")
    );
    assert!(
        resolve(
            &world,
            &aliases,
            &UiTestTarget::window(0, "choice"),
            UiTestAction::Click
        )
        .unwrap_err()
        .message
        .contains("ambiguous")
    );
}

#[test]
fn keyed_locators_follow_reorder_and_reject_removed_items() {
    let markup = r#"<html><head><style>
html, body {margin: 0; padding: 0;} list-view {width: 200px; height: 100px;} toggle {width: 24px; height: 24px;}
</style><ui-template name="row"><div data-item-key="$key"><toggle id="choice"></toggle></div></ui-template></head>
<body><list-view id="list" data-items="rows" data-item-template="row" item-height="30"></list-view></body></html>"#;
    let (mut world, aliases) = fixture_markup(1.0, markup);
    let canvas = world.lookup_by_id(aliases["Hud"].uuid()).unwrap();
    let fill = |world: &mut World, keys: &[i64]| {
        acacia_ui_mount::replace_presentation_collection(
            world
                .resource_mut::<UiDocumentStore>()
                .get_mut(canvas)
                .unwrap(),
            UiCollectionId::from_name("rows"),
            keys.iter()
                .map(|key| UiCollectionRecord::new(UiSelectionKey::Integer(*key), vec![]))
                .collect(),
        )
        .unwrap();
        ui_style_resolution_system(world);
        ui_layout_system(world);
    };
    fill(&mut world, &[10, 20]);
    let mut target = UiTestTarget::fixture("Hud", "list");
    target.item = Some(UiTestItem {
        key: 20.into(),
        element: "choice".into(),
    });
    let mut pending = PendingInput::default();
    perform(
        &mut world,
        &aliases,
        &target,
        UiTestAction::Click,
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &target,
        UiTestAction::ExpectChecked { value: true },
    )
    .unwrap();
    fill(&mut world, &[20, 10]);
    perform(
        &mut world,
        &aliases,
        &target,
        UiTestAction::Click,
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &target,
        UiTestAction::ExpectChecked { value: false },
    )
    .unwrap();
    fill(&mut world, &[10]);
    assert!(
        resolve(&world, &aliases, &target, UiTestAction::Click)
            .unwrap_err()
            .message
            .contains("not mounted")
    );
}

#[test]
fn input_before_and_after_focus_change_keeps_its_order_in_one_frame() {
    let (mut world, _) = two_windows();
    let mut pending = PendingInput::default();
    crate::input::queue(
        &mut world,
        &mut pending,
        &TestCommand::Press {
            window: 7,
            key: "Space".into(),
        },
    )
    .unwrap();
    window_action(
        &mut world,
        &mut pending,
        7,
        WindowTestAction::Focus { focused: false },
    );
    window_action(
        &mut world,
        &mut pending,
        7,
        WindowTestAction::Focus { focused: true },
    );
    crate::input::queue(
        &mut world,
        &mut pending,
        &TestCommand::Press {
            window: 7,
            key: "Space".into(),
        },
    )
    .unwrap();
    crate::input::report_frame(&mut world, &pending);
    let frames = world.resource::<WindowInputFrames>();
    let transitions = frames.get(WindowId(7)).unwrap().key_transitions();
    assert_eq!(
        transitions
            .iter()
            .map(|key| key.pressed)
            .collect::<Vec<_>>(),
        [true, false, true]
    );
    assert!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .is_none_or(|frame| !frame.is_key_held("Keyboard/Space"))
    );
}

#[test]
fn text_and_key_actions_edit_only_the_focused_field() {
    let markup = r#"<html><head><style>html,body {margin:0;padding:0;}
input {width:100px;height:30px;}</style></head><body><input id="name"></input></body></html>"#;
    let (mut world, aliases) = fixture_markup(1.0, markup);
    let target = UiTestTarget::fixture("Hud", "name");
    let mut pending = PendingInput::default();
    assert!(
        resolve(
            &world,
            &aliases,
            &target,
            UiTestAction::TypeText {
                text: "rejected".into()
            }
        )
        .unwrap_err()
        .message
        .contains("focus")
    );
    perform(
        &mut world,
        &aliases,
        &target,
        UiTestAction::Click,
        &mut pending,
    );
    perform(
        &mut world,
        &aliases,
        &target,
        UiTestAction::TypeText {
            text: "test".into(),
        },
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &target,
        UiTestAction::ExpectText {
            value: "test".into(),
        },
    )
    .unwrap();
    for pressed in [true, false] {
        for command in resolve(
            &world,
            &aliases,
            &target,
            UiTestAction::Key {
                key: "Backspace".into(),
                pressed,
            },
        )
        .unwrap()
        {
            crate::input::queue(&mut world, &mut pending, &command).unwrap();
        }
    }
    frame(&mut world, &mut pending);
    resolve(
        &world,
        &aliases,
        &target,
        UiTestAction::ExpectText {
            value: "tes".into(),
        },
    )
    .unwrap();
    window_action(
        &mut world,
        &mut pending,
        0,
        WindowTestAction::Focus { focused: false },
    );
    frame(&mut world, &mut pending);
    assert!(
        resolve(
            &world,
            &aliases,
            &target,
            UiTestAction::TypeText {
                text: "rejected".into()
            }
        )
        .is_err()
    );
}
