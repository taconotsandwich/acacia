use super::*;
#[test]
fn preview_click_selects_authored_element_in_overlay_mode() {
    crate::initialize_editor_registry();
    let mut renderer = ContributionView::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)));
    drive_preview_ui_systems(&mut renderer.app.world);

    let (alpha, beta) = {
        let state = preview_canvas_state(&renderer.app.world, entity);
        (
            preview_normalized_center(&renderer.app.world, &state, "alpha"),
            preview_normalized_center(&renderer.app.world, &state, "beta"),
        )
    };

    assert_eq!(
        renderer.ui_document_element_at_normalized(alpha).as_deref(),
        Some("alpha")
    );
    assert_eq!(
        renderer.ui_document_element_at_normalized(beta).as_deref(),
        Some("beta")
    );
    // A click on the synthetic root wrapper (no acacia-id) selects nothing,
    // matching the outline's empty-space left-click.
    assert_eq!(renderer.ui_document_element_at_normalized([0.98, 0.98]), None);
}

#[test]
fn preview_selection_highlight_matches_layout_rect_in_overlay_mode() {
    crate::initialize_editor_registry();
    let mut renderer = ContributionView::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)));
    drive_preview_ui_systems(&mut renderer.app.world);

    let expected = preview_element_rect(
        &renderer.app.world,
        &preview_canvas_state(&renderer.app.world, entity),
        "beta",
    );
    renderer.set_ui_selection_highlight(Some("beta".to_string()));
    let got = renderer
        .ui_document_selection_highlight_rect()
        .expect("selected element resolves to a rect");
    assert!(
        approx4(got, expected),
        "highlight rect {got:?} should match layout rect {expected:?}"
    );
}

#[test]
fn preview_selection_highlight_clears_and_ignores_missing_ids() {
    crate::initialize_editor_registry();
    let mut renderer = ContributionView::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)));
    drive_preview_ui_systems(&mut renderer.app.world);

    // Nothing selected -> no highlight.
    assert_eq!(renderer.ui_document_selection_highlight_rect(), None);
    // An id no live element carries (stale after a document edit) -> no highlight.
    renderer.set_ui_selection_highlight(Some("gamma".to_string()));
    assert_eq!(renderer.ui_document_selection_highlight_rect(), None);
    // Selecting resolves; clearing removes the highlight again.
    renderer.set_ui_selection_highlight(Some("alpha".to_string()));
    assert!(renderer.ui_document_selection_highlight_rect().is_some());
    renderer.set_ui_selection_highlight(None);
    assert_eq!(renderer.ui_document_selection_highlight_rect(), None);
}

/// End-to-end through the real paint path: applying the highlight and running
/// `ui_paint_system` appends four accent-coloured edge rects to the canvas draw
/// list, positioned as the outline of the selected element's layout rect. The
/// transparent fixture elements contribute no rects of their own, so the accent
/// rects are exactly the highlight.
#[test]
fn preview_selection_highlight_paints_accent_outline_into_draw_list() {
    crate::initialize_editor_registry();
    let mut renderer = ContributionView::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)));
    renderer.set_ui_selection_highlight(Some("beta".to_string()));
    drive_preview_ui_systems(&mut renderer.app.world);

    let rect = renderer
        .ui_document_selection_highlight_rect()
        .expect("beta resolves to a rect");
    renderer.apply_ui_selection_highlight();
    acacia_ui_draw::ui_paint_system(&mut renderer.app.world);

    // The palette's selection accent, straight sRGB-normalized as the paint
    // path stores colours.
    let accent =
        acacia_editor_theme::viewport::rgba_f32(acacia_editor_theme::viewport::ViewportPalette::from_theme().accent);
    let outline: Vec<acacia_ui_paint::UIRectInstance> = renderer
        .app
        .world
        .get_resource::<acacia_ui_paint::UIDrawList>()
        .expect("UI draw list present")
        .rect_instances
        .iter()
        .filter(|instance| approx4(instance.color, accent))
        .copied()
        .collect();
    assert_eq!(outline.len(), 4, "four accent edge rects expected");

    let [x, y, w, h] = rect;
    let t = acacia_editor_theme::viewport::UI_SELECTION_OUTLINE_WIDTH_PX;
    let expected = [
        ([x, y], [w, t]),
        ([x, y + h - t], [w, t]),
        ([x, y + t], [t, h - 2.0 * t]),
        ([x + w - t, y + t], [t, h - 2.0 * t]),
    ];
    for ((pos, size), instance) in expected.iter().zip(outline.iter()) {
        assert!(
            approx2(instance.position, *pos) && approx2(instance.size, *size),
            "edge rect mismatch: got pos {:?} size {:?}",
            instance.position,
            instance.size
        );
    }
}
