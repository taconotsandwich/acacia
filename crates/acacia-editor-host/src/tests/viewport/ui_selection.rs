use super::*;

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn preview_click_selects_authored_element_in_overlay_mode() {
    let mut renderer = ViewportRenderer::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)),
    );
    drive_preview_ui_systems(&mut renderer);

    let (alpha, beta) = {
        let state = preview_canvas_state(&renderer, entity);
        (
            preview_normalized_center(&state, "alpha"),
            preview_normalized_center(&state, "beta"),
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
    // A click on the synthetic root wrapper (no data-acacia-id) selects nothing,
    // matching the outline's empty-space left-click.
    assert_eq!(
        renderer.ui_document_element_at_normalized([0.98, 0.98]),
        None
    );
}

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn preview_click_selects_authored_element_in_screen_camera_mode() {
    let mut renderer = ViewportRenderer::new(320, 240);
    let camera = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(camera, acacia_render2d::Camera2D::default());
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform2D::identity());

    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_camera_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE), camera),
    );
    drive_preview_ui_systems(&mut renderer);

    let (alpha, beta) = {
        let state = preview_canvas_state(&renderer, entity);
        (
            preview_normalized_center(&state, "alpha"),
            preview_normalized_center(&state, "beta"),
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
}

// --- Preview selection highlight ------------------------------------------
// The element selected in the outline (or via preview click) drives a highlight
// rectangle the shell derives from the CURRENT layout tree. The derived rect is
// asserted against the same taffy-origin accumulation the hit-test walks, in
// both overlay and screen-camera modes -- the rect is expressed in canvas layout
// space, so it is identical across modes and the GPU applies the per-mode
// transform when it replays the outline appended to the canvas's batch range.

/// Absolute layout rect `[x, y, width, height]` of an element, accumulated from
/// taffy origins root -> element, mirroring the production highlight derivation.
#[cfg(feature = "editor-package-acacia-ui")]
fn preview_element_rect(state: &acacia_ui::MountedUiInstance, acacia_id: &str) -> [f32; 4] {
    let dom_index = preview_dom_index(state, acacia_id);
    let mut path = Vec::new();
    let mut cursor = Some(dom_index);
    while let Some(idx) = cursor {
        path.push(idx);
        cursor = state.dom().nodes[idx as usize].parent;
    }
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &idx in path.iter().rev() {
        if let Some(taffy_id) = state.nodes[idx as usize].taffy_node {
            let layout = state.layout_tree.layout(taffy_id);
            x += layout.x;
            y += layout.y;
            w = layout.width;
            h = layout.height;
        }
    }
    [x, y, w, h]
}

#[cfg(feature = "editor-package-acacia-ui")]
fn approx4(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3)
}

#[cfg(feature = "editor-package-acacia-ui")]
fn approx2(a: [f32; 2], b: [f32; 2]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-3)
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn preview_selection_highlight_matches_layout_rect_in_overlay_mode() {
    let mut renderer = ViewportRenderer::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)),
    );
    drive_preview_ui_systems(&mut renderer);

    let expected = preview_element_rect(&preview_canvas_state(&renderer, entity), "beta");
    renderer.set_ui_selection_highlight(Some("beta".to_string()));
    let got = renderer
        .ui_document_selection_highlight_rect()
        .expect("selected element resolves to a rect");
    assert!(
        approx4(got, expected),
        "highlight rect {got:?} should match layout rect {expected:?}"
    );
}

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
#[test]
fn preview_selection_highlight_matches_layout_rect_in_screen_camera_mode() {
    let mut renderer = ViewportRenderer::new(320, 240);
    let camera = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(camera, acacia_render2d::Camera2D::default());
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform2D::identity());

    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_camera_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE), camera),
    );
    drive_preview_ui_systems(&mut renderer);

    let expected = preview_element_rect(&preview_canvas_state(&renderer, entity), "alpha");
    renderer.set_ui_selection_highlight(Some("alpha".to_string()));
    let got = renderer
        .ui_document_selection_highlight_rect()
        .expect("selected element resolves to a rect");
    assert!(
        approx4(got, expected),
        "highlight rect {got:?} should match layout rect {expected:?}"
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn preview_selection_highlight_clears_and_ignores_missing_ids() {
    let mut renderer = ViewportRenderer::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)),
    );
    drive_preview_ui_systems(&mut renderer);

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
#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn preview_selection_highlight_paints_accent_outline_into_draw_list() {
    let mut renderer = ViewportRenderer::new(320, 240);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_space_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE)),
    );
    renderer.set_ui_selection_highlight(Some("beta".to_string()));
    drive_preview_ui_systems(&mut renderer);

    let rect = renderer
        .ui_document_selection_highlight_rect()
        .expect("beta resolves to a rect");
    renderer.apply_ui_selection_highlight();
    acacia_ui::systems::ui_paint_system(&mut renderer.app.world);

    // The amber selection accent, straight sRGB-normalized as the paint path
    // stores colours.
    let accent = [1.0, 210.0 / 255.0, 64.0 / 255.0, 230.0 / 255.0];
    let outline: Vec<acacia_ui_paint::UiRectInstance> = renderer
        .app
        .world
        .get_resource::<acacia_ui_paint::UiDrawList>()
        .expect("UI draw list present")
        .rect_instances
        .iter()
        .filter(|instance| approx4(instance.color, accent))
        .copied()
        .collect();
    assert_eq!(outline.len(), 4, "four accent edge rects expected");

    let [x, y, w, h] = rect;
    let t = 2.0f32;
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
