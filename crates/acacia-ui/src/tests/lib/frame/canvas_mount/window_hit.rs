// The window hit test and input read one rule, so what the hit test names at
// a point is what a press there binds to: the element it captures, the
// scrollbar it takes hold of, or nothing at all. A press stops on the canvas
// where it lands, so one on a disabled control binds nothing, and no canvas
// behind a bar or a control is offered it.

use super::input::{
    ON_COVER, ON_FIELD, ON_PADDING, ON_TARGET, PAST_PANEL, input_world, mount_controls, pointer, settle,
};
use super::*;
use acacia_ui_mount::systems::controls::is_within_disabled_control;
use acacia_ui_mount::systems::window_hit::{UICanvasTarget, hit_test_window};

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
    Element(acacia_core::Entity, acacia_core::Entity),
    Scrollbar(acacia_core::Entity, acacia_core::Entity),
    Nothing,
}

/// A canvas with a box filling it, to draw under a host.
const BACK_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#back { width: 100%; height: 100%; }
</style></head><body><div id="back"></div></body></html>"#;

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

/// Controls mounted at `#panel` with their field disabled, and a canvas of
/// [`BACK_DOC`] drawn under the host over the whole window: the host sees
/// nothing of a point its mount takes, the canvas under it sees every point.
fn over_a_back_canvas(world: &mut World, host: acacia_core::Entity) {
    let back = world.spawn();
    world.add_component(
        back,
        UICanvas {
            sort_order: -1,
            ..overlay(loaded(BACK_DOC), PRIMARY_WINDOW_ID)
        },
    );
    let panel = element(world, host, "panel");
    let child = mount_controls(world, host, panel);
    let field = element(world, child, "field");
    with_canvas_mut(world, child, |world, state| {
        assert_eq!(
            acacia_ui_mount::set_presentation_enabled(world, state, field, false),
            Ok(true)
        );
    });
    settle(world);
}

fn open_menu(world: &mut World, host: acacia_core::Entity, modal: bool) {
    mounted_at_panel(world, host);
    let menu = node_index(world, host, "#menu");
    let cover = node_index(world, host, "#cover");
    let behavior = acacia_ui_mount::UIPopupBehavior {
        modal,
        ..acacia_ui_mount::UIPopupBehavior::default()
    };
    assert!(with_canvas_mut(world, host, |world, state| {
        state.open_popup(world, menu, UIPopupAnchor::Element(cover), BELOW, behavior)
    }));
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
    (over_a_back_canvas, &[ON_FIELD, ON_TARGET, ON_HOST_BAR, PAST_PANEL]),
];

/// What the window hit test says a press at `at` lands on, and so binds to.
fn named(world: &World, at: [f32; 2]) -> (Option<UICanvasTarget>, Binding) {
    let store = world.resource::<UIDocumentStore>();
    let Some(hit) = hit_test_window(world, &store, PRIMARY_WINDOW_ID, at) else {
        return (None, Binding::Nothing);
    };
    let views = acacia_ui_mount::UIWorldViews::new(world);
    let binding = match &hit.target {
        UICanvasTarget::Element(node) => {
            let state = store.get(hit.canvas).expect("the hit canvas is mounted");
            if is_within_disabled_control(views.tree(state), *node) {
                Binding::Nothing
            } else {
                Binding::Element(hit.canvas, *node)
            }
        }
        UICanvasTarget::Scrollbar(bar) => Binding::Scrollbar(hit.canvas, bar.node),
    };
    (Some(hit.target), binding)
}

/// Every box's scroll offset on every canvas.
fn offsets(world: &World) -> Vec<(acacia_core::Entity, acacia_core::Entity, [f32; 2])> {
    let store = world.resource::<UIDocumentStore>();
    let views = acacia_ui_mount::UIWorldViews::new(world);
    let mut out = Vec::new();
    for (&canvas, state) in store.iter() {
        let view = views.tree(state);
        for node in view.pre_order() {
            out.push((canvas, node, view.scroll_offset(node)));
        }
    }
    out
}

/// What a press at `at` binds to once input has routed it: the element it
/// captured, or else the bar it took hold of or paged, or nothing.
fn bound(world: &mut World, at: [f32; 2]) -> Binding {
    let before = offsets(world);
    pointer(world, at, &["LeftButton"]);
    let mut bindings: Vec<Binding> = world
        .resource::<acacia_ui_input::UIPointerCapture>()
        .bound_on(PRIMARY_WINDOW_ID)
        .map(|(_, canvas, node)| Binding::Element(canvas, node))
        .collect();
    let store = world.resource::<UIDocumentStore>();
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
    let mut seen = [false; 4];
    for (scene, points) in SCENES {
        for &at in *points {
            let (mut world, host) = input_world();
            scene(&mut world, host);
            let (target, named) = named(&world, at);
            seen[match (&target, &named) {
                (Some(UICanvasTarget::Element(_)), Binding::Nothing) => 3,
                (Some(UICanvasTarget::Element(_)), _) => 0,
                (Some(UICanvasTarget::Scrollbar(_)), _) => 1,
                (None, _) => 2,
            }] = true;
            assert_eq!(bound(&mut world, at), named, "a press at {at:?}");
        }
    }
    assert_eq!(
        seen, [true; 4],
        "the points land on an element, a bar, nothing and a disabled control"
    );
}
