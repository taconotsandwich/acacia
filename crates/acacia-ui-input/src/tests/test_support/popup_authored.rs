use super::*;
pub fn moving_between_tooltip_anchors_starts_a_new_delay_and_leaving_closes_it() {
    let (mut world, canvas) = page();
    let first = node_index(&world, canvas, "#hint-a");
    let second = node_index(&world, canvas, "#hint-b");
    wait(&mut world, 0.0, [20.0, 10.0]);
    wait(&mut world, 0.51, [20.0, 10.0]);
    assert!(up(&world, canvas, first));
    wait(&mut world, 0.0, [100.0, 10.0]);
    assert!(!up(&world, canvas, first));
    assert!(!up(&world, canvas, second));
    wait(&mut world, 0.3, [100.0, 10.0]);
    assert!(!up(&world, canvas, second));
    wait(&mut world, 0.21, [100.0, 10.0]);
    assert!(up(&world, canvas, second));
    wait(&mut world, 0.0, [180.0, 90.0]);
    assert!(!up(&world, canvas, second));
}

pub fn context_click_opens_at_the_pointer_without_dismissing_its_own_menu() {
    let (mut world, canvas) = page();
    let menu = node_index(&world, canvas, "#menu");
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &["RightButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0], &[]);
    settle(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let popup = store.get(canvas).unwrap().popups.entry(menu).unwrap();
    assert_eq!(popup.anchor, acacia_ui_mount::UIPopupAnchor::Point([20.0, 10.0]));
    assert_eq!(popup.origin(), Some([20.0, 10.0]));
    drop(store);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [180.0, 90.0], &[]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [180.0, 90.0], &["LeftButton"]);
    assert!(!up(&world, canvas, menu));
    assert_eq!(closed(&world), vec![(menu, acacia_ui_api::UIPopupReason::ClickAway)]);
}

/// A menu with no room on its side is pushed back inside the window over
/// what opened it, never flipped to the other side: one opened at the
/// bottom right corner lifts over the pointer, and one asked for on the
/// right of an anchor at the right edge overlaps that anchor. A dialog
/// still flips, and a menu that says it may flip does.
pub fn a_menu_without_room_is_clamped_into_the_window_rather_than_flipped() {
    let (mut world, canvas) = page();
    let (menu, menu_flip, dialog) = (
        node_index(&world, canvas, "#menu"),
        node_index(&world, canvas, "#menu-flip"),
        node_index(&world, canvas, "#dialog"),
    );
    let side = |side| acacia_ui_api::UIPopupPlacement {
        side,
        alignment: acacia_ui_api::UIPopupAlignment::Start,
        offset: acacia_ui_api::UILengthPercentage::px(5.0),
    };
    let origin = |world: &mut World, node, point, placement| {
        with_canvas_mut(world, canvas, |world, state| {
            state.close_popup(world, node);
            state.open_popup(
                world,
                node,
                acacia_ui_mount::UIPopupAnchor::Point(point),
                placement,
                acacia_ui_mount::UIPopupBehavior::menu(),
            );
        });
        settle(world);
        let store = world.resource::<UIDocumentStore>();
        store.get(canvas).unwrap().popups.entry(node).unwrap().origin()
    };
    let (bottom, right) = (
        side(acacia_ui_api::UIPopupSide::Bottom),
        side(acacia_ui_api::UIPopupSide::Right),
    );
    assert_eq!(
        origin(&mut world, menu, [190.0, 90.0], bottom),
        Some([140.0, 70.0]),
        "the 60x30 menu stays below and is pushed up and left into 200x100"
    );
    assert_eq!(
        origin(&mut world, menu, [190.0, 10.0], right),
        Some([140.0, 10.0]),
        "a menu asked for on the right overlaps an anchor at the right edge"
    );
    assert_eq!(
        origin(&mut world, dialog, [190.0, 90.0], bottom),
        Some([140.0, 55.0]),
        "a dialog with room above flips there"
    );
    assert_eq!(
        origin(&mut world, menu_flip, [190.0, 10.0], right),
        Some([125.0, 10.0]),
        "a menu that may flip opens on the left"
    );
}

/// An element that keeps its secondary press for itself raises no menu
/// of the element around it, and the rest of that element still does.
pub fn an_element_keeping_its_secondary_press_raises_no_menu_around_it() {
    let (mut world, canvas) = page();
    let menu = node_index(&world, canvas, "#c-menu");
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [170.0, 10.0], &["RightButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [170.0, 10.0], &[]);
    settle(&mut world);
    assert!(!up(&world, canvas, menu));
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [200.0, 10.0], &[]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [200.0, 10.0], &["RightButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [200.0, 10.0], &[]);
    settle(&mut world);
    assert!(up(&world, canvas, menu));
}

pub fn authored_dialog_submission_closes_and_restores_focus() {
    let (mut world, canvas) = page();
    let opener = node_index(&world, canvas, "#a");
    let dialog = node_index(&world, canvas, "#dialog");
    let accept = node_index(&world, canvas, "#accept");
    // A press takes no focus to a button, as in Slint; Tab brings it to
    // the opener.
    tab_key(&mut world);
    assert_eq!(
        world.resource::<UIDocumentStore>().get(canvas).unwrap().focused_node,
        Some(opener)
    );
    hold_keys(&mut world, &["Enter"]);
    settle(&mut world);
    hold_keys(&mut world, &[]);
    assert!(up(&world, canvas, dialog));
    assert_eq!(
        world.resource::<UIDocumentStore>().get(canvas).unwrap().focused_node,
        Some(accept)
    );
    hold_keys(&mut world, &["Enter"]);
    settle(&mut world);
    assert!(!up(&world, canvas, dialog));
    assert!(addressed(&world, (UIEventId::Submit, UIEventPhase::End)).contains(&(canvas, dialog)));
    assert_eq!(
        world.resource::<UIDocumentStore>().get(canvas).unwrap().focused_node,
        Some(opener)
    );
}

pub(crate) fn settle(world: &mut World) {
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    settle_documents(world);
    ui_popup_placement_system(world);
    ui_semantics_system(world);
}

pub(crate) fn page() -> (World, acacia_core::Entity) {
    let (mut world, canvas) = navigation_world(PAGE);
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    settle(&mut world);
    (world, canvas)
}

pub(crate) fn wait(world: &mut World, seconds: f32, position: [f32; 2]) {
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(seconds);
    hover_at(world, position);
    settle(world);
}

pub(crate) const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#a, #b { position: absolute; width: 50px; height: 20px; }
#a { left: 0; top: 0; } #b { left: 80px; top: 0; }
[popover], dialog { width: 60px; height: 30px; margin: 0; padding: 0; border: 0; background-color: red; }
#accept, #cancel { width: 30px; height: 20px; }
#c { position: absolute; left: 160px; top: 0; width: 50px; height: 20px; }
#keep { position: absolute; left: 0; top: 0; width: 20px; height: 20px; }
</style></head><body>
<button id="a" command="show-modal" commandfor="dialog" interestfor="hint-a" acacia-contextmenu="menu"></button><button id="b" interestfor="hint-b"></button>
<div id="c" acacia-contextmenu="c-menu"><div id="keep" acacia-contextmenu="none"></div></div>
<menu id="c-menu" popover="auto"></menu>
<div id="hint-a" popover="hint">A</div>
<div id="hint-b" popover="hint">B</div>
<menu id="menu" popover="auto"></menu>
<menu id="menu-flip" popover="auto" style="position-try-fallbacks: flip-inline;"></menu>
<dialog id="dialog" style="position-try-fallbacks: flip-block;">
<button id="accept" type="submit"></button><button id="cancel" type="cancel"></button>
</dialog>
</body></html>"#;
