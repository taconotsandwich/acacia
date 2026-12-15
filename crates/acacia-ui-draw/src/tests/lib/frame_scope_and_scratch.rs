

// -----------------------------------------------------------------------
// Per-frame scoping and reused per-pass scratch
// -----------------------------------------------------------------------

#[test]
fn paint_reuses_overlay_draw_entry_capacity() {
    let (mut world, _) = world_with_text_in_container(100.0, "paint");
    let mut overlay = UIOverlayDrawList::new();
    overlay.entries.reserve(16);
    let capacity = overlay.entries.capacity();
    world.insert_resource(overlay);

    ui_paint_system(&mut world);

    let overlay = world
        .get_resource::<UIOverlayDrawList>()
        .expect("overlay draw list should be restored after paint");
    assert_eq!(overlay.entries.len(), 1);
    assert!(overlay.entries.capacity() >= capacity);
    assert!(world.get_resource::<UIScreenCameraDrawList>().is_none());
    assert!(world.get_resource::<UIWorldSpaceDrawList>().is_none());
}

#[test]
fn paint_does_not_create_missing_draw_entry_lists() {
    let (mut world, _) = world_with_text_in_container(100.0, "paint");

    ui_paint_system(&mut world);

    assert!(world.get_resource::<UIOverlayDrawList>().is_none());
    assert!(world.get_resource::<UIScreenCameraDrawList>().is_none());
    assert!(world.get_resource::<UIWorldSpaceDrawList>().is_none());
}
