//! What the windows mean is stated again after every change a statement can
//! show, and not while every canvas and window stays as it was stated.

use super::*;
use crate::ecs_dom::collect_pre_order;
use crate::popup::{UIPopupAnchor, UIPopupBehavior};
use crate::systems::accessibility::STATED;
use crate::systems::scroll::scroll_to;
use crate::systems::{ui_accessibility_publish_system, ui_semantics_system};
use crate::test_support::systems::{
    PLATFORM_DOC, SECOND_WINDOW, mount_routed_canvas, platform_id, settle_documents, stated, two_window_input_world,
    with_canvas_mut,
};
use acacia_core::Entity as Canvas;
use acacia_ui_layout::DirtyFlags;
use acacia_window::{WindowAccessibility, WindowAccessibilityUpdate, WindowState, Windows};

/// A scroller whose two rows are taller than it is, and a dialog.
const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#scroller { width: 60px; height: 60px; overflow: auto; }
#first, #second { width: 60px; height: 40px; }
</style></head><body><div id="scroller"><button id="first">One</button><button id="second">Two</button></div>
<dialog id="dialog"><button id="inside">OK</button></dialog></body></html>"#;

/// What the platform would be handed about the primary window and the
/// second one.
type Updates = [Option<WindowAccessibilityUpdate>; 2];

/// Two windows with a canvas each, brought to where frames that change
/// nothing leave them.
fn world_of(primary: &str, second: &str) -> (World, Canvas, Canvas) {
    let (mut world, on_primary, on_second) = two_window_input_world(primary, second);
    world.insert_resource(WindowAccessibility::default());
    frame(&mut world);
    frame(&mut world);
    STATED.set(0);
    (world, on_primary, on_second)
}

/// One frame up to the statement, then what a paint leaves: no element waits
/// for a pass.
fn frame(world: &mut World) -> Updates {
    settle_documents(world);
    ui_semantics_system(world);
    ui_accessibility_publish_system(world);
    let canvases: Vec<Canvas> = world
        .resource::<UIDocumentStore>()
        .iter()
        .map(|(&canvas, _)| canvas)
        .collect();
    for canvas in canvases {
        with_canvas_mut(world, canvas, |world, state| {
            for node in collect_pre_order(world, state.root()) {
                state.clear_dirty(world, node, DirtyFlags::all());
            }
        });
    }
    let mut exchange = world.resource_mut::<WindowAccessibility>();
    [
        exchange.take_update(PRIMARY_WINDOW_ID),
        exchange.take_update(SECOND_WINDOW),
    ]
}

/// How many times the windows were stated since the last call.
fn stated_times() -> usize {
    STATED.replace(0)
}

/// Run frames until one states nothing, and say that one did.
fn comes_to_rest(world: &mut World) -> bool {
    frame(world);
    frame(world);
    stated_times();
    frame(world);
    stated_times() == 0
}

#[test]
fn frames_that_change_nothing_state_nothing() {
    let (mut world, _, _) = world_of(PLATFORM_DOC, PAGE);

    for _ in 0..3 {
        assert_eq!(frame(&mut world), [None, None]);
    }
    assert_eq!(stated_times(), 0, "every window is what it was stated from");
}

#[test]
fn a_mark_of_any_kind_has_the_windows_stated_at_its_frame() {
    for flag in [
        DirtyFlags::STYLE_DIRTY,
        DirtyFlags::LAYOUT_DIRTY,
        DirtyFlags::PAINT_DIRTY,
        DirtyFlags::SEMANTICS_DIRTY,
    ] {
        let (mut world, canvas, _) = world_of(PLATFORM_DOC, PAGE);
        let go = node_index(&world, canvas, "#go");

        with_canvas_mut(&mut world, canvas, |world, state| {
            state.mark_local(world, go, flag);
        });
        frame(&mut world);
        assert_eq!(stated_times(), 1, "what {flag:?} stands for may show");
        assert!(comes_to_rest(&mut world), "the frames after {flag:?} was taken");
    }
}

#[test]
fn a_mark_made_after_the_tree_was_derived_has_the_windows_stated() {
    let (mut world, canvas, _) = world_of(PLATFORM_DOC, PAGE);
    let go = node_index(&world, canvas, "#go");

    with_canvas_mut(&mut world, canvas, |world, state| {
        state.mark_local(world, go, DirtyFlags::PAINT_DIRTY);
    });
    ui_accessibility_publish_system(&mut world);
    ui_accessibility_publish_system(&mut world);
    assert_eq!(stated_times(), 2, "nothing is kept while an element waits");
}

#[test]
fn a_name_given_to_an_element_is_stated() {
    let (mut world, canvas, _) = world_of(PLATFORM_DOC, PAGE);
    let go = node_index(&world, canvas, "#go");

    with_canvas_mut(&mut world, canvas, |world, state| {
        state.set_value_slot(world, go, "aria-label", "run");
    });
    let [primary, second] = frame(&mut world);
    let primary = primary.expect("the name is a change");
    assert_eq!(
        stated(&primary, platform_id(&world, canvas, "go")).name.as_deref(),
        Some("run")
    );
    assert_eq!(second, None, "the other window is as it was");
    assert!(comes_to_rest(&mut world));
}

#[test]
fn a_change_on_the_second_window_is_stated_there() {
    let (mut world, _, on_second) = world_of(PLATFORM_DOC, PAGE);
    let first = node_index(&world, on_second, "#first");

    with_canvas_mut(&mut world, on_second, |world, state| {
        state.set_value_slot(world, first, "aria-label", "uno");
    });
    let [primary, second] = frame(&mut world);
    let second = second.expect("the name is a change");
    assert_eq!(
        stated(&second, platform_id(&world, on_second, "first")).name.as_deref(),
        Some("uno")
    );
    assert_eq!(primary, None);
}

#[test]
fn a_box_scrolled_is_stated_where_it_is_now() {
    let (mut world, _, on_second) = world_of(PLATFORM_DOC, PAGE);
    let scroller = node_index(&world, on_second, "#scroller");
    let first = platform_id(&world, on_second, "first");

    let moved = with_canvas_mut(&mut world, on_second, |world, state| {
        scroll_to(world, state, scroller, [0.0, 20.0])
    });
    assert_eq!(moved, Some([0.0, 20.0]));
    let [_, second] = frame(&mut world);
    let second = second.expect("a box moved");
    assert!(stated(&second, first).bounds[1] < 0.0, "{second:?}");
    assert!(comes_to_rest(&mut world));
}

#[test]
fn a_window_that_changes_size_or_scale_is_stated_again() {
    let (mut world, _, _) = world_of(PLATFORM_DOC, PAGE);
    let window = |id, width, scale_factor| WindowState {
        id,
        width,
        height: 100,
        scale_factor,
        ..WindowState::default()
    };
    let set = |world: &mut World, width, scale_factor| {
        let mut windows = Windows::from_primary(window(PRIMARY_WINDOW_ID, width, scale_factor));
        windows.insert(window(SECOND_WINDOW, 200, 1.0));
        world.insert_resource(windows);
        world.insert_resource(window(PRIMARY_WINDOW_ID, width, scale_factor));
        frame(world)
    };

    let [primary, second] = set(&mut world, 300, 1.0);
    let primary = primary.expect("the window is wider");
    let root = primary.root.expect("a window has a root");
    assert_eq!(stated(&primary, root).bounds, [0.0, 0.0, 300.0, 100.0]);
    assert_eq!(second, None);

    let [primary, _] = set(&mut world, 300, 2.0);
    let primary = primary.expect("the same pixels hold a canvas half as large");
    assert!(!primary.changed.is_empty(), "{primary:?}");
    assert!(comes_to_rest(&mut world));
}

#[test]
fn a_canvas_put_on_a_window_and_one_taken_off_are_stated() {
    let (mut world, _, _) = world_of(PLATFORM_DOC, PAGE);

    let added = mount_routed_canvas(&mut world, PAGE, PRIMARY_WINDOW_ID, 1);
    let [primary, _] = frame(&mut world);
    let primary = primary.expect("another canvas is on the window");
    let first = platform_id(&world, added, "first");
    assert_eq!(stated(&primary, first).name.as_deref(), Some("One"));
    assert!(comes_to_rest(&mut world));

    world.resource_mut::<UIDocumentStore>().remove(added);
    let [primary, _] = frame(&mut world);
    let primary = primary.expect("the canvas is gone");
    assert!(primary.removed.contains(&first), "{primary:?}");
    assert!(primary.changed.iter().any(|node| Some(node.id) == primary.root));
}

#[test]
fn a_canvas_a_modal_dialog_covers_leaves_the_tree_and_comes_back() {
    let (mut world, front, _) = world_of(PAGE, PAGE);
    let back = mount_routed_canvas(&mut world, PLATFORM_DOC, PRIMARY_WINDOW_ID, -1);
    assert!(comes_to_rest(&mut world));
    let go = platform_id(&world, back, "go");
    let dialog = node_index(&world, front, "#dialog");

    with_canvas_mut(&mut world, front, |world, state| {
        state.open_popup(
            world,
            dialog,
            UIPopupAnchor::Point([0.0, 0.0]),
            acacia_ui_api::UIPopupPlacement {
                side: acacia_ui_api::UIPopupSide::Bottom,
                alignment: acacia_ui_api::UIPopupAlignment::Start,
                offset: acacia_ui_api::UILengthPercentage::ZERO,
            },
            UIPopupBehavior::modal(),
        );
    });
    let [primary, _] = frame(&mut world);
    let primary = primary.expect("the dialog is open");
    assert!(primary.removed.contains(&go), "{primary:?}");
    assert!(comes_to_rest(&mut world));

    with_canvas_mut(&mut world, front, |world, state| {
        state.close_popup(world, dialog);
    });
    let [primary, _] = frame(&mut world);
    let primary = primary.expect("the dialog is closed");
    assert_eq!(stated(&primary, go).name.as_deref(), Some("go"));
}

#[test]
fn an_opacity_the_compositor_carries_states_nothing() {
    let (mut world, canvas, _) = world_of(PLATFORM_DOC, PAGE);
    let go = node_index(&world, canvas, "#go");

    world
        .get_component_mut::<crate::components::UIComputedStyle>(go)
        .expect("styled")
        .set_compositor_opacity(Some(0.5));
    assert_eq!(frame(&mut world), [None, None]);
    assert_eq!(stated_times(), 0, "no statement reads an opacity");
}

#[test]
fn an_exchange_put_in_place_of_the_one_stated_to_is_told_everything() {
    let (mut world, canvas, on_second) = world_of(PLATFORM_DOC, PAGE);

    world.insert_resource(WindowAccessibility::default());
    let [primary, second] = frame(&mut world);
    let primary = primary.expect("the exchange holds nothing of the window");
    let root = primary.root.expect("a window has a root");
    assert_eq!(stated(&primary, root).bounds, [0.0, 0.0, 200.0, 100.0]);
    assert_eq!(
        stated(&primary, platform_id(&world, canvas, "go")).name.as_deref(),
        Some("go")
    );
    let second = second.expect("nor of the second one");
    assert_eq!(
        stated(&second, platform_id(&world, on_second, "first")).name.as_deref(),
        Some("One")
    );
    assert_eq!(frame(&mut world), [None, None], "it holds both now");
}

#[test]
fn a_window_the_exchange_forgot_is_stated_again_in_full() {
    let (mut world, canvas, _) = world_of(PLATFORM_DOC, PAGE);

    world.resource_mut::<WindowAccessibility>().forget(PRIMARY_WINDOW_ID);
    let [primary, second] = frame(&mut world);
    let primary = primary.expect("the exchange holds nothing of the window");
    let root = primary.root.expect("a window has a root");
    assert_eq!(stated(&primary, root).bounds, [0.0, 0.0, 200.0, 100.0]);
    assert_eq!(
        stated(&primary, platform_id(&world, canvas, "go")).name.as_deref(),
        Some("go")
    );
    assert_eq!(second, None, "the other window is held as it was stated");
    assert_eq!(frame(&mut world), [None, None]);
}
