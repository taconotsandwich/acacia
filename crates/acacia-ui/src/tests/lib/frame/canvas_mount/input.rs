use acacia_ui_mount::UIActionQueueExt;
// A mounted canvas takes input through its host: inside its element's content
// box, where the host itself would have reached the element, and never where
// the host draws something over it. What it takes, the host does not see.

use super::*;

/// A field across the top of the mounted canvas and a box filling the rest.
pub(super) const CONTROLS_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#field { position: absolute; left: 0; top: 0; width: 120px; height: 20px; }
#target { position: absolute; left: 0; top: 30px; width: 100%; height: 100%; }
</style></head><body><input id="field" type="text"></input><div id="target"></div></body></html>"#;

/// Where `#panel`'s content box, at (92, 72) and 376 by 276, has the mounted
/// `#target` and `#field` under it, clear of `#cover` at (100, 100).
pub(super) const ON_TARGET: [f32; 2] = [300.0, 200.0];
pub(super) const ON_FIELD: [f32; 2] = [102.0, 82.0];
/// On `#cover`, which the host draws after the panel.
pub(super) const ON_COVER: [f32; 2] = [120.0, 120.0];
/// In the panel's padding, outside its content box.
pub(super) const ON_PADDING: [f32; 2] = [86.0, 66.0];
/// Past the panel altogether.
pub(super) const PAST_PANEL: [f32; 2] = [700.0, 500.0];

/// [`host_world`] with everything routing reads.
pub(super) fn input_world() -> (World, acacia_core::Entity) {
    input_world_of(HOST_DOC)
}

/// [`host_world_of`] with everything routing reads.
pub(super) fn input_world_of(markup: &str) -> (World, acacia_core::Entity) {
    let (mut world, host) = host_world_of(markup);
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    (world, host)
}

/// Every pass from the canvases to their paint, text and popups included.
pub(super) fn settle(world: &mut World) {
    ui_canvas_sync_system(world);
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_popup_placement_system(world);
    ui_paint_system(world);
}

/// Mount a canvas of [`CONTROLS_DOC`] at `element` of `host`.
pub(super) fn mount_controls(
    world: &mut World,
    host: acacia_core::Entity,
    element: acacia_core::Entity,
) -> acacia_core::Entity {
    let child = world.spawn();
    world.add_component(child, overlay(loaded(CONTROLS_DOC), OTHER_WINDOW));
    world.add_component(child, UICanvasMount::new(host, element));
    settle(world);
    child
}

/// Route one frame in which the window's pointer is at `position` holding
/// exactly `buttons`.
pub(super) fn pointer(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
    route_frame(world);
}

/// The canvas and node of every action of `kind` this frame published.
pub(super) fn sent(world: &World, kind: (UIEventId, UIEventPhase)) -> Vec<(acacia_core::Entity, acacia_core::Entity)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == kind)
        .map(|record| (record.canvas, record.node))
        .collect()
}

/// Press at `position`, report where the press went, and let go.
pub(super) fn press(world: &mut World, position: [f32; 2]) -> Vec<(acacia_core::Entity, acacia_core::Entity)> {
    pointer(world, position, &["LeftButton"]);
    let pressed = sent(world, (UIEventId::Press, UIEventPhase::Start));
    pointer(world, position, &[]);
    pressed
}

#[test]
fn a_press_inside_a_mounted_canvas_reaches_its_element_and_not_the_host() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let target = node_index(&world, child, "#target");

    assert_eq!(press(&mut world, ON_TARGET), vec![(child, target)]);
}

#[test]
fn what_the_host_draws_over_the_mount_or_around_it_takes_its_own_press() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let target = node_index(&world, child, "#target");
    let cover = node_index(&world, host, "#cover");
    let panel_node = node_index(&world, host, "#panel");

    assert_eq!(press(&mut world, ON_TARGET), vec![(child, target)]);
    assert_eq!(
        press(&mut world, ON_COVER),
        vec![(host, cover)],
        "the host's later box is drawn over the mounted canvas"
    );
    assert_eq!(
        press(&mut world, ON_PADDING),
        vec![(host, panel_node)],
        "the mounted canvas is the content box, not the element's padding"
    );
}

#[test]
fn a_mounted_canvas_takes_no_press_where_its_element_is_clipped() {
    let (mut world, host) = input_world();
    let inner = element(&world, host, "inner");
    let child = mount_controls(&mut world, host, inner);
    let field = node_index(&world, child, "#field");
    let body = node_index(&world, host, "body");

    // `#inner` is 60 tall at (600, 80) in a scroller 100 tall, so its top 20
    // show and the rest is cut away.
    assert_eq!(press(&mut world, [650.0, 90.0]), vec![(child, field)]);
    assert_eq!(
        press(&mut world, [650.0, 120.0]),
        vec![(host, body)],
        "a press where the scroller cut the element away is the host's"
    );
}

#[test]
fn a_popup_the_host_opens_over_a_mounted_canvas_takes_the_press_first() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let target = node_index(&world, child, "#target");
    let cover = node_index(&world, host, "#cover");
    let menu = node_index(&world, host, "#menu");
    // Below `#cover`, which puts the menu at (100, 150) and 100 by 50.
    let on_menu = [150.0, 175.0];
    assert_eq!(press(&mut world, on_menu), vec![(child, target)]);

    with_canvas_mut(&mut world, host, |world, state| {
        state.open_popup(
            world,
            menu,
            UIPopupAnchor::Element(cover),
            BELOW,
            acacia_ui_mount::UIPopupBehavior::default(),
        );
    });
    settle(&mut world);
    assert_eq!(
        press(&mut world, on_menu),
        vec![(host, menu)],
        "the menu is written inside the panel, and still drawn over the canvas \
         mounted there"
    );
}

#[test]
fn a_pointer_a_mounted_canvas_took_stays_its_own_outside_the_mount() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let target = node_index(&world, child, "#target");

    pointer(&mut world, ON_TARGET, &["LeftButton"]);
    pointer(&mut world, PAST_PANEL, &["LeftButton"]);
    pointer(&mut world, PAST_PANEL, &[]);
    assert_eq!(
        sent(&world, (UIEventId::Press, UIEventPhase::End)),
        vec![(child, target)],
        "the element that took the press hears it lift wherever it went"
    );
}

#[test]
fn a_field_in_a_mounted_canvas_takes_focus_and_the_keys() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let field = node_index(&world, child, "#field");

    press(&mut world, ON_FIELD);
    assert_eq!(canvas(&world, child).focused_node, Some(field));
    type_text(&mut world, PRIMARY_WINDOW_ID, "hi");
    assert_eq!(field_text(&world, child, field), "hi");

    // The caret the field paints is where the platform composes, on the
    // window, inside the content box the canvas is mounted in.
    settle(&mut world);
    pointer(&mut world, ON_FIELD, &[]);
    let area = candidate_areas(&world)
        .last()
        .copied()
        .flatten()
        .expect("a focused field says where the platform composes");
    assert!(
        (92.0..212.0).contains(&area.x()) && (72.0..92.0).contains(&area.y()),
        "the caret is in the field at (92, 72) on the window: {area:?}"
    );
}

#[test]
fn a_window_position_is_mapped_into_a_mounted_canvas_through_its_element() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let target = node_index(&world, child, "#target");

    let state = canvas(&world, child);
    assert_eq!(
        canvas_position_from_window(&world, &state, ON_TARGET),
        Some([208.0, 128.0])
    );
    assert_eq!(hit_test_canvas_from_window(&world, &state, ON_TARGET), Some(target));
    assert_eq!(
        canvas_position_from_window(&world, &state, PAST_PANEL),
        None,
        "a point outside the content box is not on the mounted canvas"
    );
}

fn assert_hovered(world: &World, entity: acacia_core::Entity, selector: &str, expected: bool) {
    let state = canvas(world, entity);
    let views = acacia_ui_mount::UIWorldViews::new(world);
    let view = views.tree(&state);
    let node = view.query_selector(selector).unwrap();
    assert_eq!(
        view.pseudo_state(node).contains(acacia_ui_style::PseudoState::HOVER),
        expected,
        "{selector} on {entity:?}"
    );
}

#[test]
fn a_mount_host_resolves_its_hover_style_over_the_mounted_canvas() {
    let markup = HOST_DOC.replace("#panel {", "#panel:hover { background-color: #ff0000; }\n#panel {");
    let (mut world, host) = input_world_of(&markup);
    let panel = element(&world, host, "panel");
    mount_controls(&mut world, host, panel);

    pointer(&mut world, ON_TARGET, &[]);
    settle(&mut world);
    assert_hovered(&world, host, "#panel", true);
    {
        let state = canvas(&world, host);
        let panel = state.query_selector(&world, "#panel").unwrap();
        let color = state.style(&world, panel).background_color;
        assert_eq!([color.r(), color.g(), color.b(), color.a()], [1.0, 0.0, 0.0, 1.0]);
    }

    pointer(&mut world, PAST_PANEL, &[]);
    settle(&mut world);
    assert_hovered(&world, host, "#panel", false);
    let state = canvas(&world, host);
    let panel = state.query_selector(&world, "#panel").unwrap();
    assert_eq!(state.style(&world, panel).background_color.a(), 0.0);
}

#[test]
fn hover_reaches_each_mount_host_and_clears_when_the_pointer_leaves() {
    let (mut world, host) = input_world();
    let panel = element(&world, host, "panel");
    let child = mount_controls(&mut world, host, panel);
    let target = element(&world, child, "target");
    let inner = mount_controls(&mut world, child, target);

    pointer(&mut world, ON_TARGET, &[]);
    for (entity, selector) in [(host, "#panel"), (child, "#target"), (inner, "#target")] {
        assert_hovered(&world, entity, selector, true);
    }

    pointer(&mut world, PAST_PANEL, &[]);
    for (entity, selector) in [(host, "#panel"), (child, "#target"), (inner, "#target")] {
        assert_hovered(&world, entity, selector, false);
    }
}

#[test]
fn a_host_scrollbar_over_a_mount_takes_the_press_before_the_mounted_canvas() {
    let (mut world, host) = input_world();
    let inner = element(&world, host, "inner");
    mount_controls(&mut world, host, inner);

    assert!(
        press(&mut world, [695.0, 90.0]).is_empty(),
        "the scrollbar takes the press before any document element"
    );
    let scroller = node_index(&world, host, "#scroller");
    assert!(
        acacia_ui_mount::UIWorldViews::new(&world)
            .tree(&canvas(&world, host))
            .scroll_offset(scroller)[1]
            > 0.0
    );
}
