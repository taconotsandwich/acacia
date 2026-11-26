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

pub(in crate::systems) fn node_rect_count(world: &World, entity: acacia_core::Entity, idx: u32) -> usize {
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
