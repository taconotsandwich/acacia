// The window hit test and input read one rule, so what the hit test names at
// a point is what a press there binds to: the element it captures, the
// scrollbar it takes hold of, or nothing at all.

use super::input::{
    ON_COVER, ON_FIELD, ON_PADDING, ON_TARGET, PAST_PANEL, input_world, mount_controls, pointer, settle,
};
use super::*;
use acacia_ui_mount::systems::window_hit::{UiCanvasTarget, hit_test_window};

/// Below `#cover`, where the host's menu opens over the mounted canvas.
const ON_MENU: [f32; 2] = [150.0, 175.0];
/// On the bar of `#scroller`, over its second row `#inner`.
const ON_HOST_BAR: [f32; 2] = [695.0, 90.0];
/// On the mounted field where `#inner` shows inside the scroller.
const ON_INNER_FIELD: [f32; 2] = [650.0, 90.0];
/// Where the scroller has cut `#inner` away.
const PAST_INNER: [f32; 2] = [650.0, 120.0];

/// What a press binds to.
#[derive(Debug, PartialEq)]
enum Binding {
    Element(acacia_core::Entity, u32),
    Scrollbar(acacia_core::Entity, u32),
    Nothing,
}

/// A host of [`HOST_DOC`] set up one way, and the points to press on it.
type Scene = (fn(&mut World, acacia_core::Entity), &'static [[f32; 2]]);

/// Controls mounted at `#panel`.
fn mounted_at_panel(world: &mut World, host: acacia_core::Entity) {
    let panel = element(world, host, "panel");
    mount_controls(world, host, panel);
}

/// Controls mounted at `#inner`, which the scroller shows only the top of.
fn mounted_in_scroller(world: &mut World, host: acacia_core::Entity) {
    let inner = element(world, host, "inner");
    mount_controls(world, host, inner);
}

/// Controls mounted at `#panel` under the host's menu, opened below `#cover`.
fn menu_over_mount(world: &mut World, host: acacia_core::Entity) {
    open_menu(world, host, false);
}

/// [`menu_over_mount`] with the menu modal.
fn modal_menu_over_mount(world: &mut World, host: acacia_core::Entity) {
    open_menu(world, host, true);
}

fn open_menu(world: &mut World, host: acacia_core::Entity, modal: bool) {
    mounted_at_panel(world, host);
    let menu = node_index(world, host, "#menu");
    let cover = node_index(world, host, "#cover");
    let behavior = acacia_ui_mount::UiPopupBehavior {
        modal,
        ..acacia_ui_mount::UiPopupBehavior::default()
    };
    assert!(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(host)
            .expect("the host is mounted")
            .open_popup(menu, UiPopupAnchor::Element(cover), BELOW, behavior)
    );
    settle(world);
}

const SCENES: &[Scene] = &[
    (
        mounted_at_panel,
        &[ON_TARGET, ON_FIELD, ON_COVER, ON_PADDING, PAST_PANEL, ON_HOST_BAR],
    ),
    (mounted_in_scroller, &[ON_INNER_FIELD, PAST_INNER, ON_HOST_BAR]),
    (menu_over_mount, &[ON_MENU, ON_TARGET]),
    (modal_menu_over_mount, &[ON_MENU, ON_TARGET]),
];

/// What the window hit test says a press at `at` binds to.
fn named(world: &World, at: [f32; 2]) -> Binding {
    let store = world.resource::<UiDocumentStore>();
    match hit_test_window(world, &store, PRIMARY_WINDOW_ID, at) {
        Some(hit) => match hit.target {
            UiCanvasTarget::Element(node) => Binding::Element(hit.canvas, node),
            UiCanvasTarget::Scrollbar(bar) => Binding::Scrollbar(hit.canvas, bar.node),
        },
        None => Binding::Nothing,
    }
}

/// Every box's scroll offset on every canvas.
fn offsets(world: &World) -> Vec<(acacia_core::Entity, u32, [f32; 2])> {
    let store = world.resource::<UiDocumentStore>();
    store
        .iter()
        .flat_map(|(&canvas, state)| {
            state
                .view()
                .live_nodes()
                .map(move |node| (canvas, node.index(), node.state().scroll_offset))
        })
        .collect()
}

/// What a press at `at` binds to once input has routed it: the element it
/// captured, or else the bar it took hold of or paged, or nothing.
fn bound(world: &mut World, at: [f32; 2]) -> Binding {
    let before = offsets(world);
    pointer(world, at, &["LeftButton"]);
    let mut bindings: Vec<Binding> = world
        .resource::<acacia_ui_input::UiPointerCapture>()
        .bound_on(PRIMARY_WINDOW_ID)
        .map(|(_, canvas, node)| Binding::Element(canvas, node))
        .collect();
    let store = world.resource::<UiDocumentStore>();
    bindings.extend(
        store
            .iter()
            .filter_map(|(&canvas, state)| state.scrollbar_grab.map(|grab| Binding::Scrollbar(canvas, grab.node))),
    );
    drop(store);
    // A press on a track pages its box rather than holding the bar. A press
    // that captured an element may scroll it into view, which is no paging.
    if bindings.is_empty() {
        bindings.extend(
            offsets(world)
                .into_iter()
                .filter(|moved| !before.contains(moved))
                .map(|(canvas, node, _)| Binding::Scrollbar(canvas, node)),
        );
    }
    assert!(
        bindings.len() <= 1,
        "a press at {at:?} binds one thing at most: {bindings:?}"
    );
    bindings.pop().unwrap_or(Binding::Nothing)
}

#[test]
fn the_window_hit_test_names_what_a_press_binds_to() {
    let mut seen = [false; 3];
    for (scene, points) in SCENES {
        for &at in *points {
            let (mut world, host) = input_world();
            scene(&mut world, host);
            let named = named(&world, at);
            seen[match named {
                Binding::Element(..) => 0,
                Binding::Scrollbar(..) => 1,
                Binding::Nothing => 2,
            }] = true;
            assert_eq!(bound(&mut world, at), named, "a press at {at:?}");
        }
    }
    assert_eq!(seen, [true; 3], "the points land on an element, a bar and nothing");
}
