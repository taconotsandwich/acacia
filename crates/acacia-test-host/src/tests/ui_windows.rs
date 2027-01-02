use super::*;
use acacia_core::engine::window_id_from_raw;
use acacia_input::injection::PendingInput;
use acacia_test::{TestWindow, UITestItem, WindowTestAction};
use acacia_window::Windows;
use {
    acacia_ui_api::UICollectionId,
    acacia_ui_mount::{UICollectionRecord, UISelectionKey},
};

fn perform(
    world: &mut World,
    aliases: &BTreeMap<String, NodeId>,
    target: &UITestTarget,
    action: UITestAction,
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
    acacia_window::sync_window_input_feed(world);
    acacia_ui_input::ui_input_system(world);
    acacia_window::sync_input_cursor_commands(world);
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

fn two_windows() -> (World, BTreeMap<String, NodeId>) {
    let (mut world, aliases) = fixture(1.0);
    let canvas = mount_canvas_in(&mut world, CHOICE_MARKUP);
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(canvas)
        .unwrap()
        .target_window = window_id_from_raw(7);
    let mut windows = Windows::from_primary(world.resource::<WindowState>().clone());
    windows.insert(WindowState {
        id: window_id_from_raw(7),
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
    let target = UITestTarget::window("Inspector", "choice");
    let mut pending = PendingInput::default();
    window_action(
        &mut world,
        &mut pending,
        "Inspector",
        WindowTestAction::Focus { focused: true },
    );
    perform(&mut world, &aliases, &target, UITestAction::Click, &mut pending);
    resolve(&world, &aliases, &target, UITestAction::ExpectChecked { value: true }).unwrap();
    resolve(
        &world,
        &aliases,
        &UITestTarget::window(window_id_from_raw(0), "choice"),
        UITestAction::ExpectChecked { value: false },
    )
    .unwrap();
    let frames = world.resource::<WindowInputFrames>();
    assert_eq!(
        frames.get(window_id_from_raw(7)).unwrap().cursor_position(),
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
    let target = UITestTarget::window(window_id_from_raw(7), "choice");
    let mut pending = PendingInput::default();
    perform(&mut world, &aliases, &target, UITestAction::PointerDown, &mut pending);
    window_action(
        &mut world,
        &mut pending,
        window_id_from_raw(7),
        WindowTestAction::Focus { focused: false },
    );
    frame(&mut world, &mut pending);
    let frames = world.resource::<WindowInputFrames>();
    assert!(frames.get(window_id_from_raw(7)).unwrap().focus_lost());
    assert!(
        !frames
            .get(window_id_from_raw(7))
            .unwrap()
            .buttons()
            .contains(acacia_window::PointerButton::Left)
    );
    drop(frames);
    window_action(
        &mut world,
        &mut pending,
        window_id_from_raw(7),
        WindowTestAction::Focus { focused: true },
    );
    frame(&mut world, &mut pending);
    resolve(&world, &aliases, &target, UITestAction::ExpectChecked { value: false }).unwrap();
    perform(&mut world, &aliases, &target, UITestAction::Click, &mut pending);
    resolve(&world, &aliases, &target, UITestAction::ExpectChecked { value: true }).unwrap();
}

#[test]
fn duplicate_window_titles_and_occluded_canvases_fail_instead_of_clicking_another_control() {
    let (mut world, aliases) = two_windows();
    world
        .resource_mut::<Windows>()
        .get_mut(window_id_from_raw(7))
        .unwrap()
        .title = "Acacia".into();
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::window("Acacia", "choice"),
            UITestAction::Click
        )
        .unwrap_err()
        .message
        .contains("ambiguous")
    );
    let _overlay = mount_canvas_in(&mut world, CHOICE_MARKUP);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "choice"),
            UITestAction::Click
        )
        .unwrap_err()
        .message
        .contains("occluded")
    );
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::window(window_id_from_raw(0), "choice"),
            UITestAction::Click
        )
        .unwrap_err()
        .message
        .contains("ambiguous")
    );
}

#[test]
fn keyed_locators_follow_reorder_and_reject_removed_items() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body {margin: 0; padding: 0;} acacia-list-view {width: 200px; height: 100px;} input {width: 24px; height: 24px;}
</style><template name="row">
  <div acacia-item-key="$key" style="height: 30px"><input id="choice" type="checkbox"></div>
</template></head>
<body><acacia-list-view id="list" acacia-items="rows"
acacia-item-template="row"></acacia-list-view></body></html>"#;
    let (mut world, aliases) = fixture_markup(1.0, markup);
    let canvas = world.lookup_by_id(aliases["Hud"].value()).unwrap();
    let fill = |world: &mut World, keys: &[i64]| {
        UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
            acacia_ui_mount::replace_presentation_collection(
                world,
                state,
                UICollectionId::from_name("rows"),
                keys.iter()
                    .map(|key| UICollectionRecord::new(UISelectionKey::Integer(*key), vec![]))
                    .collect(),
            )
            .unwrap();
        })
        .unwrap();
        ui_style_resolution_system(world);
        ui_layout_system(world);
    };
    fill(&mut world, &[10, 20]);
    let mut target = UITestTarget::fixture("Hud", "list");
    target.item = Some(UITestItem {
        key: 20.into(),
        element: "choice".into(),
    });
    let mut pending = PendingInput::default();
    perform(&mut world, &aliases, &target, UITestAction::Click, &mut pending);
    resolve(&world, &aliases, &target, UITestAction::ExpectChecked { value: true }).unwrap();
    fill(&mut world, &[20, 10]);
    perform(&mut world, &aliases, &target, UITestAction::Click, &mut pending);
    resolve(&world, &aliases, &target, UITestAction::ExpectChecked { value: false }).unwrap();
    fill(&mut world, &[10]);
    assert!(
        resolve(&world, &aliases, &target, UITestAction::Click)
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
        window_id_from_raw(7),
        WindowTestAction::Focus { focused: false },
    );
    window_action(
        &mut world,
        &mut pending,
        window_id_from_raw(7),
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
    let transitions = frames.get(window_id_from_raw(7)).unwrap().key_transitions();
    assert_eq!(
        transitions.iter().map(|key| key.pressed).collect::<Vec<_>>(),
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
    let markup = r#"<!DOCTYPE html><html><head><style>html,body {margin:0;padding:0;}
input {width:100px;height:30px;}</style></head><body><input id="name"></input></body></html>"#;
    let (mut world, aliases) = fixture_markup(1.0, markup);
    let target = UITestTarget::fixture("Hud", "name");
    let mut pending = PendingInput::default();
    assert!(
        resolve(
            &world,
            &aliases,
            &target,
            UITestAction::TypeText {
                text: "rejected".into()
            }
        )
        .unwrap_err()
        .message
        .contains("focus")
    );
    perform(&mut world, &aliases, &target, UITestAction::Click, &mut pending);
    perform(
        &mut world,
        &aliases,
        &target,
        UITestAction::TypeText { text: "test".into() },
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &target,
        UITestAction::ExpectText { value: "test".into() },
    )
    .unwrap();
    for pressed in [true, false] {
        for command in resolve(
            &world,
            &aliases,
            &target,
            UITestAction::Key {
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
        UITestAction::ExpectText { value: "tes".into() },
    )
    .unwrap();
    window_action(
        &mut world,
        &mut pending,
        window_id_from_raw(0),
        WindowTestAction::Focus { focused: false },
    );
    frame(&mut world, &mut pending);
    assert!(
        resolve(
            &world,
            &aliases,
            &target,
            UITestAction::TypeText {
                text: "rejected".into()
            }
        )
        .is_err()
    );
}

/// A browser chrome drawn above its page: the chrome's `#browser-content`
/// holds the page canvas, which states the lower sort order.
const CHROME: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#address { position: absolute; left: 0; top: 0; width: 200px; height: 20px; }
#browser-content { position: absolute; left: 0; top: 40px; width: 200px; height: 160px; }
</style></head><body><input id="address"><div id="browser-content"></div></body></html>"#;

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#site-search { position: absolute; left: 8px; top: 8px; width: 120px; height: 24px; }
</style></head><body><input id="site-search"></body></html>"#;

/// [`CHROME`] with a menu written inside `#browser-content` that it can open
/// below `#address`, over the page, holding a checkbox.
const CHROME_WITH_MENU: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#address { position: absolute; left: 0; top: 0; width: 200px; height: 20px; }
#browser-content { position: absolute; left: 0; top: 40px; width: 200px; height: 160px; }
#menu { width: 160px; height: 60px; }
#remember { display: block; margin: 0; width: 160px; height: 60px; }
</style></head><body><input id="address"><div id="browser-content">
<div id="menu"><input id="remember" type="checkbox"></div></div></body></html>"#;

/// The [`CHROME`] canvas as `Chrome` at sort order 11, and the [`PAGE`]
/// canvas as `Page` at sort order 10, mounted at the chrome's
/// `#browser-content`.
fn mounted_page() -> (World, BTreeMap<String, NodeId>) {
    mounted_page_in(CHROME)
}

/// [`mounted_page`] with the chrome written as `chrome`.
fn mounted_page_in(chrome: &str) -> (World, BTreeMap<String, NodeId>) {
    let (mut world, aliases) = fixture_markup(1.0, chrome);
    let chrome = world.lookup_by_id(aliases["Hud"].value()).unwrap();
    let content = UIDocumentStore::with_instance_mut(&mut world, chrome, |world, state| {
        state.sort_order = acacia_app::SortOrder::new(11);
        state.element_handle(world, "browser-content").unwrap()
    })
    .unwrap();
    let entity = mount_canvas_in(&mut world, PAGE);
    let node = NodeId::new(world.assign_id(entity));
    UIDocumentStore::with_instance_mut(&mut world, entity, |world, page| {
        page.sort_order = acacia_app::SortOrder::new(10);
        page.mount = Some(acacia_ui_mount::systems::mount::CanvasMount::new(
            acacia_ui_mount::UICanvasMount::new(chrome, content),
        ));
        acacia_ui_mount::systems::canvas_sync::mark_canvas_layout_dirty(world, page);
    })
    .unwrap();
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let aliases = BTreeMap::from([("Chrome".into(), aliases["Hud"]), ("Page".into(), node)]);
    (world, aliases)
}

#[test]
fn a_canvas_mounted_in_a_host_drawn_above_it_takes_clicks_and_text_at_its_element() {
    let (mut world, aliases) = mounted_page();
    let search = UITestTarget::fixture("Page", "site-search");
    let mut pending = PendingInput::default();
    perform(&mut world, &aliases, &search, UITestAction::Click, &mut pending);
    perform(
        &mut world,
        &aliases,
        &search,
        UITestAction::TypeText { text: "  the  ".into() },
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &search,
        UITestAction::ExpectText {
            value: "  the  ".into(),
        },
    )
    .unwrap();
    let address = UITestTarget::fixture("Chrome", "address");
    resolve(
        &world,
        &aliases,
        &address,
        UITestAction::ExpectText { value: "".into() },
    )
    .unwrap();
    perform(&mut world, &aliases, &address, UITestAction::Click, &mut pending);
    perform(
        &mut world,
        &aliases,
        &address,
        UITestAction::TypeText { text: "url".into() },
        &mut pending,
    );
    resolve(
        &world,
        &aliases,
        &address,
        UITestAction::ExpectText { value: "url".into() },
    )
    .unwrap();
    resolve(
        &world,
        &aliases,
        &search,
        UITestAction::ExpectText {
            value: "  the  ".into(),
        },
    )
    .unwrap();
}

#[test]
fn a_host_popup_over_a_mounted_page_covers_its_element_and_takes_the_click() {
    let (mut world, aliases) = mounted_page_in(CHROME_WITH_MENU);
    let search = UITestTarget::fixture("Page", "site-search");
    let remember = UITestTarget::fixture("Chrome", "remember");
    resolve(&world, &aliases, &search, UITestAction::Click).unwrap();

    let chrome = world.lookup_by_id(aliases["Chrome"].value()).unwrap();
    UIDocumentStore::with_instance_mut(&mut world, chrome, |world, state| {
        let menu = state.query_selector(world, "#menu").unwrap();
        let address = state.query_selector(world, "#address").unwrap();
        let below = acacia_ui_api::UIPopupPlacement {
            side: acacia_ui_api::UIPopupSide::Bottom,
            alignment: acacia_ui_api::UIPopupAlignment::Start,
            offset: acacia_ui_api::UILengthPercentage {
                value: 0.0,
                unit: acacia_ui_api::UILengthPercentageUnit::Px,
            },
        };
        assert!(state.open_popup(
            world,
            menu,
            acacia_ui_mount::UIPopupAnchor::Element(address),
            below,
            acacia_ui_mount::UIPopupBehavior::default(),
        ));
    })
    .unwrap();
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_popup_placement_system(&mut world);

    let covered = resolve(&world, &aliases, &search, UITestAction::Click).unwrap_err();
    assert!(
        covered.message.contains("occluded"),
        "the menu over the page covers its field: {covered:?}"
    );
    let mut pending = PendingInput::default();
    perform(&mut world, &aliases, &remember, UITestAction::Click, &mut pending);
    resolve(&world, &aliases, &remember, UITestAction::ExpectChecked { value: true }).unwrap();
}
