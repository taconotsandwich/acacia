//! Which canvases of a window something modal keeps focus, keys and assistive
//! technology from.

use super::*;
use crate::canvas::UICanvasMount;
use crate::popup::{UIPopupAnchor, UIPopupBehavior};
use crate::systems::canvas_sync::mark_canvas_layout_dirty;
use crate::systems::focus::settle::covered;
use crate::systems::mount::CanvasMount;
use crate::test_support::systems::{
    BELOW, mount_routed_canvas, settle_documents, two_window_input_world, with_canvas_mut,
};
use acacia_core::Entity as Canvas;

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel, #dialog, #slot { width: 60px; height: 30px; }
</style></head><body><button id="action">Act</button><div id="panel"></div>
<dialog id="dialog"><div id="slot"></div></dialog></body></html>"#;

/// The primary window's `front` canvas over its `back` one, and the canvas of
/// another window.
fn windows() -> (World, [Canvas; 3]) {
    let (mut world, front, elsewhere) = two_window_input_world(PAGE, PAGE);
    let back = mount_routed_canvas(&mut world, PAGE, PRIMARY_WINDOW_ID, -1);
    settle_documents(&mut world);
    (world, [front, back, elsewhere])
}

/// A [`PAGE`] canvas mounted at the element `id` of `host`.
fn mount(world: &mut World, host: Canvas, id: &str) -> Canvas {
    let element = canvas(world, host)
        .element_handle(world, id)
        .expect("the page authors the element");
    let page = mount_routed_canvas(world, PAGE, PRIMARY_WINDOW_ID, 0);
    with_canvas_mut(world, page, |world, state| {
        state.mount = Some(CanvasMount::new(UICanvasMount { host, element }));
        mark_canvas_layout_dirty(world, state);
    });
    settle_documents(world);
    page
}

/// Open `canvas`'s dialog as `behavior` says.
fn open(world: &mut World, canvas: Canvas, behavior: UIPopupBehavior) {
    let dialog = node_index(world, canvas, "#dialog");
    with_canvas_mut(world, canvas, |world, state| {
        assert!(state.open_popup(world, dialog, UIPopupAnchor::Point([0.0, 0.0]), BELOW, behavior));
    });
    settle_documents(world);
}

fn close(world: &mut World, canvas: Canvas) {
    let dialog = node_index(world, canvas, "#dialog");
    with_canvas_mut(world, canvas, |world, state| {
        state.close_popup(world, dialog);
    });
    settle_documents(world);
}

fn covers<const N: usize>(world: &World, canvases: [Canvas; N]) -> [bool; N] {
    let store = world.resource::<UIDocumentStore>();
    canvases.map(|canvas| covered(world, &store, canvas))
}

#[test]
fn a_modal_dialog_covers_the_canvases_behind_it_on_its_window() {
    let (mut world, canvases @ [front, back, _]) = windows();
    open(&mut world, front, UIPopupBehavior::modal());
    assert_eq!(covers(&world, canvases), [false, true, false]);
    close(&mut world, front);
    assert_eq!(covers(&world, canvases), [false; 3]);

    open(&mut world, back, UIPopupBehavior::modal());
    assert_eq!(
        covers(&world, canvases),
        [false; 3],
        "the canvas drawn over the dialog is not behind it"
    );
}

#[test]
fn a_dialog_that_is_not_modal_covers_no_canvas() {
    let (mut world, canvases @ [front, ..]) = windows();
    open(&mut world, front, UIPopupBehavior::menu());
    assert_eq!(covers(&world, canvases), [false; 3]);
}

#[test]
fn of_two_canvases_with_a_modal_dialog_only_the_one_behind_is_covered() {
    let (mut world, canvases @ [front, back, _]) = windows();
    open(&mut world, front, UIPopupBehavior::modal());
    open(&mut world, back, UIPopupBehavior::modal());
    assert_eq!(covers(&world, canvases), [false, true, false]);
}

#[test]
fn a_canvas_mounted_behind_a_modal_dialog_is_covered_and_one_inside_it_is_not() {
    let (mut world, [front, back, _]) = windows();
    let inside = mount(&mut world, front, "slot");
    let beside = mount(&mut world, front, "panel");
    let behind = mount(&mut world, back, "panel");
    open(&mut world, front, UIPopupBehavior::modal());
    assert_eq!(
        covers(&world, [front, inside, beside, back, behind]),
        [false, false, true, true, true]
    );
}

/// A mounted canvas's dialog is drawn over the whole window canvas it is
/// under, so the host and what else is mounted in it are behind it.
#[test]
fn the_dialog_of_a_mounted_canvas_covers_its_host() {
    let (mut world, [front, back, _]) = windows();
    let opener = mount(&mut world, front, "panel");
    let sibling = mount(&mut world, front, "panel");
    let window = [opener, sibling, front, back];
    open(&mut world, opener, UIPopupBehavior::modal());
    assert_eq!(covers(&world, window), [false, true, true, true]);

    open(&mut world, front, UIPopupBehavior::modal());
    let uncovered = covers(&world, window).iter().filter(|&&covered| !covered).count();
    assert_eq!(
        uncovered, 1,
        "one dialog on a window has its keys, however many are open"
    );
}

#[test]
fn assistive_technology_is_told_of_nothing_behind_a_modal_dialog() {
    let (mut world, [front, back, _]) = windows();
    world.insert_resource(acacia_window::WindowAccessibility::default());
    publish(&mut world).unwrap();
    let action = platform_id(&world, back, "action");

    open(&mut world, front, UIPopupBehavior::menu());
    let menu = publish(&mut world).unwrap();
    assert!(!menu.removed.contains(&action));

    close(&mut world, front);
    open(&mut world, front, UIPopupBehavior::modal());
    let modal = publish(&mut world).unwrap();
    assert!(modal.removed.contains(&action));
    let dialog = platform_id(&world, front, "dialog");
    assert!(stated(&modal, dialog).modal);

    close(&mut world, front);
    let closed = publish(&mut world).unwrap();
    assert_eq!(
        stated(&closed, action).role,
        acacia_window::WindowAccessibilityRole::Button
    );
}
