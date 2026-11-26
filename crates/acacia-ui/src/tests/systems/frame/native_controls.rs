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
