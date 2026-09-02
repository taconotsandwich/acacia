/// Run the parts of a frame an interaction depends on, in schedule order:
/// EarlyUpdate routes input, then LateUpdate re-resolves the styles and
/// transitions the interaction dirtied.
fn interaction_frame(world: &mut World) {
    ui_input_system(world);
    ui_style_resolution_system(world);
    ui_transition_system(world);
}

fn pointer_frame(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    world
        .resource_mut::<acacia_input::InputResource>()
        .drive_pointer(position, buttons);
    interaction_frame(world);
}

fn type_frame(world: &mut World, position: [f32; 2], typed: &str) {
    {
        let input = world.resource_mut::<acacia_input::InputResource>();
        input.drive_pointer(position, &[] as &[&str]);
        input.raw_state.keyboard.begin_frame();
        input.raw_state.keyboard.push_text(typed);
    }
    interaction_frame(world);
}

fn key_frame(world: &mut World, position: [f32; 2], keys: &[&str]) {
    {
        let input = world.resource_mut::<acacia_input::InputResource>();
        input.drive_pointer(position, &[] as &[&str]);
        input.drive_keyboard_held(keys);
    }
    interaction_frame(world);
}

pub(super) fn canvas(
    world: &World,
    entity: acacia_core::Entity,
) -> acacia_ecs::Borrow<'_, UICanvasState> {
    acacia_ecs::Borrow::map(world.get_resource::<UiDocumentStore>().unwrap(), |store| {
        store.get(entity).unwrap()
    })
}

const TOGGLE_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><toggle id="t"></toggle></body></html>"#;

#[test]
fn native_toggle_click_flips_checked_state() {
    let (mut world, entity) = input_canvas(TOGGLE_DOC, 200, 200);
    let t = node_index(&world, entity, "#t");
    assert!(!canvas(&world, entity).dom.node(t).is_checked());

    // A click is press then release on the same node.
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        canvas(&world, entity).dom.node(t).is_checked(),
        "click should flip the toggle on"
    );
    assert!(
        canvas(&world, entity)
            .dom
            .node(t)
            .dirty
            .contains(DirtyFlags::PAINT_DIRTY),
        "flipping the toggle should repaint it"
    );

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        !canvas(&world, entity).dom.node(t).is_checked(),
        "a second click should flip the toggle back off"
    );
}

#[test]
fn native_checked_toggle_paints_a_checkmark() {
    let (mut world, _entity) = input_canvas(TOGGLE_DOC, 200, 200);
    // Baseline paint with the toggle unchecked.
    ui_paint_system(&mut world);
    let unchecked_rects = world.resource::<UiDrawList>().rect_instances.len();

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);
    let checked_rects = world.resource::<UiDrawList>().rect_instances.len();
    assert!(
        checked_rects > unchecked_rects,
        "a checked toggle should emit an extra checkmark rect ({unchecked_rects} -> {checked_rects})"
    );
}

#[test]
fn native_control_decoration_paints_over_image_backed_box_art() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t {
  width: 24px;
  height: 24px;
  background-image: url("fill.png");
  border-width: 4px;
  border-image: url("frame.png") 4 fill / 4px;
}
</style></head><body><toggle id="t" checked="true"></toggle></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);

    ui_paint_system(&mut world);

    let batches = &world.resource::<UiDrawList>().batches;
    let final_image = batches
        .iter()
        .rposition(|batch| batch.kind == BatchKind::Image)
        .expect("image-backed control should emit image batches");
    let overlay_rect = batches
        .iter()
        .enumerate()
        .skip(final_image + 1)
        .find(|(_, batch)| batch.kind == BatchKind::Rect);
    assert!(
        overlay_rect.is_some(),
        "native control decoration must be batched after background and nine-slice art: {batches:?}"
    );
}

#[test]
fn native_disabled_toggle_ignores_click() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><toggle id="t" disabled="true"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let t = node_index(&world, entity, "#t");

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(
        !canvas(&world, entity).dom.node(t).is_checked(),
        "a disabled toggle must not respond to clicks"
    );
    assert!(
        world
            .resource::<UiActionStream>()
            .iter()
            .all(|record| !matches!(
                record.event.kind,
                UiActionKind::PointerDown | UiActionKind::PointerUp | UiActionKind::Click
            )),
        "a disabled toggle must not dispatch activation pointer actions"
    );
}

#[test]
fn disabled_control_descendant_is_inert_and_does_not_steal_focus() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 80px; height: 24px; }
#b { width: 80px; height: 24px; }
#inner { width: 80px; height: 24px; }
</style></head><body><input id="f"></input><button id="b" disabled="true"><span id="inner">No</span></button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let input = node_index(&world, entity, "#f");

    pointer_frame(&mut world, [20.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 12.0], &[]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    // The stream never drains; read forward from here instead.
    let cursor = world.resource::<UiActionStream>().next_cursor();

    pointer_frame(&mut world, [100.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [100.0, 12.0], &[]);

    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(input),
        "a disabled subtree must not mutate focus"
    );
    assert!(
        world
            .resource::<UiActionStream>()
            .iter()
            .filter(|record| record.event.sequence >= cursor)
            .all(|record| !matches!(
                record.event.kind,
                UiActionKind::PointerDown | UiActionKind::PointerUp | UiActionKind::Click
            )),
        "a disabled subtree must not dispatch activation pointer actions"
    );
}

#[test]
fn native_checked_toggle_restyles_with_checked_rule() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
#t:checked { background-color: red; }
</style></head><body><toggle id="t"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let t = node_index(&world, entity, "#t");

    // Unchecked: the `:checked` rule does not apply, so the toggle keeps its
    // default (transparent) background.
    assert!(
        canvas(&world, entity)
            .dom
            .node(t)
            .computed_style
            .background_color
            .a
            < 0.01,
        "unchecked toggle should not carry the :checked background"
    );

    // The input pass flips `checked` and the frame's style pass re-resolves the
    // newly dirty node, so the `:checked` rule is visible in this same frame.
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(canvas(&world, entity).dom.node(t).is_checked());
    let bg = canvas(&world, entity)
        .dom
        .node(t)
        .computed_style
        .background_color;
    assert!(
        (bg.r - 1.0).abs() < 0.01 && bg.a > 0.99,
        "checked toggle should restyle to the :checked red background, got {bg:?}"
    );

    // Unchecking restyles back to the default (transparent) background.
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(!canvas(&world, entity).dom.node(t).is_checked());
    assert!(
        canvas(&world, entity)
            .dom
            .node(t)
            .computed_style
            .background_color
            .a
            < 0.01,
        "unchecking should drop the :checked background"
    );
}

#[test]
fn post_input_checked_transition_paints_its_start_value_without_a_jump() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; background-color: transparent; transition: background-color 1s linear; }
#t:checked { background-color: red; }
</style></head><body><toggle id="t"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let toggle = node_index(&world, entity, "#t");

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);

    {
        let state = canvas(&world, entity);
        let background = state.dom.node(toggle).computed_style.background_color;
        assert!(
            background.a < 0.01,
            "a newly detected transition must paint its start value in the interaction frame, got {background:?}"
        );
        assert!(
            state.transitions.contains_key(&toggle),
            "the checked transition should remain active for subsequent frames"
        );
    }

    let mut empty_nodes = Vec::new();
    let state = world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap();
    tick_transitions_for_canvas(state, 0.5, &mut empty_nodes);
    let halfway = state.dom.node(toggle).computed_style.background_color;
    assert!(
        (halfway.r - 0.5).abs() < 0.02 && (halfway.a - 0.5).abs() < 0.02,
        "the transition should advance smoothly from its start on the next tick, got {halfway:?}"
    );
}

#[test]
fn checked_descendant_style_invalidates_cached_paint_geometry() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 40px; height: 20px; }
#inner { width: 20px; height: 20px; }
#t:checked #inner { background-color: red; }
</style></head><body><toggle id="t"><span id="inner"></span></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let inner = node_index(&world, entity, "#inner");
    ui_paint_system(&mut world);
    assert_eq!(node_rect_count(&world, entity, inner), 0);

    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);

    assert!(
        node_rect_count(&world, entity, inner) > 0,
        "a descendant restyled by :checked must invalidate its cached paint geometry"
    );
}

pub(super) fn node_layout(
    world: &World,
    entity: acacia_core::Entity,
    idx: u32,
) -> acacia_ui_layout::LayoutResult {
    let state = canvas(world, entity);
    let taffy_id = state.dom.nodes[idx as usize].taffy_node.unwrap();
    state.layout_tree.layout(taffy_id)
}

fn node_rect_count(world: &World, entity: acacia_core::Entity, idx: u32) -> usize {
    canvas(world, entity)
        .geometry_cache
        .get(idx)
        .map_or(0, |geo| geo.rects.len())
}

#[test]
fn visibility_hidden_paints_nothing_but_holds_layout_space() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 30px; height: 20px; background-color: red; visibility: hidden; }
#b { width: 40px; height: 20px; background-color: blue; }
</style></head><body><div id="a"></div><div id="b"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let a = node_index(&world, entity, "#a");
    let b = node_index(&world, entity, "#b");

    // The hidden element paints no geometry despite its background-color...
    assert_eq!(
        node_rect_count(&world, entity, a),
        0,
        "visibility:hidden element must paint no rects"
    );
    // ...while its visible sibling still paints.
    assert!(
        node_rect_count(&world, entity, b) > 0,
        "the visible sibling should still paint its background"
    );

    // Layout space is preserved (unlike display:none): #a keeps its 30px box
    // and pushes #b to x=30 within the flex row.
    assert_eq!(
        node_layout(&world, entity, a).width,
        30.0,
        "a hidden element still occupies its width"
    );
    let b_x = node_layout(&world, entity, b).x;
    assert!(
        (b_x - 30.0).abs() < 0.01,
        "the hidden element holds layout space, pushing the sibling to x=30, got {b_x}"
    );
}

#[test]
fn visibility_hidden_element_is_not_hit_testable() {
    let base = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 100px; height: 100px; __VIS__ }
</style></head><body><div id="a"></div></body></html>"#;

    // Visible: a point over #a hits #a.
    let visible = base.replace("__VIS__", "");
    let (world, entity) = input_canvas(&visible, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visible element should be hit"
    );

    // Hidden: the same point no longer hits #a; it falls through to an
    // ancestor, matching CSS `visibility: hidden` non-interactivity.
    let hidden = base.replace("__VIS__", "visibility: hidden;");
    let (world, entity) = input_canvas(&hidden, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_ne!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visibility:hidden element must not be hit"
    );
}

#[test]
fn visibility_inherits_but_visible_child_reveals_and_stays_interactive() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#parent { width: 100px; height: 40px; display: flex; visibility: hidden; }
#inherited { width: 40px; height: 40px; background-color: red; }
#revealed { width: 40px; height: 40px; background-color: blue; visibility: visible; }
</style></head><body><div id="parent"><div id="inherited"></div><div id="revealed"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let inherited = node_index(&world, entity, "#inherited");
    let revealed = node_index(&world, entity, "#revealed");

    // The child that inherits `hidden` paints nothing...
    assert_eq!(
        node_rect_count(&world, entity, inherited),
        0,
        "a child inheriting hidden visibility paints nothing"
    );
    // ...while the child that sets `visibility: visible` reveals itself.
    assert!(
        node_rect_count(&world, entity, revealed) > 0,
        "a visibility:visible child of a hidden parent must paint"
    );

    // The revealed child is hit-testable; the inheriting-hidden child is not.
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [60.0, 10.0]),
        Some(revealed),
        "the revealed child should be hit-testable"
    );
    assert_ne!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(inherited),
        "the inheriting-hidden child must not be hit"
    );
}
