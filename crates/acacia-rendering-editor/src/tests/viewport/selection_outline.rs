use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewExtension};
use acacia_editor_theme::viewport::{ViewportPalette, rgba_f32, with_alpha};
use acacia_gizmos::GizmoAxis;
use acacia_render::{OutlineKind, SelectionOutline};

use super::*;
use crate::viewport::selection_outline::{HOVER_RING_ALPHA, SELECTED_RING_ALPHA};

/// Picks its entity wherever the pointer rests.
struct PickEverywhere(Entity);

impl WorldViewExtension for PickEverywhere {
    fn pick_ray(&self, _context: &WorldViewContext<'_>, _origin: Vec3, _direction: Vec3) -> Option<(f32, Entity)> {
        Some((1.0, self.0))
    }
}

fn kinds(renderer: &ViewportRenderer) -> Vec<OutlineKind> {
    renderer
        .selection_outline()
        .shapes
        .iter()
        .map(|shape| shape.kind)
        .collect()
}

/// Two selected boxes, `first` and the active `active` at the origin, a
/// `hovered` box the pointer picks wherever it rests, and a `bare` box.
fn boxes() -> ViewportRenderer {
    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer, Some((Vec3::splat(-0.5), Vec3::splat(0.5))), 0);
    gizmo::node_at(&mut renderer, "first", Vec3::new(-2.0, 0.0, 0.0));
    gizmo::node_at(&mut renderer, "active", Vec3::ZERO);
    let hovered = gizmo::node_at(&mut renderer, "hovered", Vec3::new(2.0, 0.0, 0.0));
    gizmo::node_at(&mut renderer, "bare", Vec3::new(0.0, 3.0, 0.0));
    renderer.extensions.push(Box::new(PickEverywhere(hovered)));
    renderer.set_selection(&["first".to_string(), "active".to_string()]);
    renderer
}

#[test]
fn outline_rings_each_selected_node_with_the_active_node_last() {
    let renderer = boxes();
    let outline = renderer.selection_outline();
    assert_eq!(kinds(&renderer), [OutlineKind::Selected, OutlineKind::Active]);
    assert!(outline.shapes.iter().all(|shape| shape.triangles.len() == 12));
    assert_eq!(outline.shapes[0].triangles[0][0], [-2.5, -0.5, -0.5]);
    assert_eq!(outline.shapes[1].triangles[0][0], [-0.5, -0.5, -0.5]);

    let palette = ViewportPalette::from_theme();
    assert_eq!(outline.style.active, rgba_f32(palette.accent));
    assert_eq!(
        outline.style.selected,
        rgba_f32(with_alpha(palette.accent, SELECTED_RING_ALPHA))
    );
    assert_eq!(
        outline.style.hovered,
        rgba_f32(with_alpha(palette.text_2, HOVER_RING_ALPHA))
    );
    assert_eq!(outline.style.hidden_opacity, 0.35);
    assert_eq!((outline.style.selection_width, outline.style.hover_width), (2.0, 1.0));
}

#[test]
fn outline_widths_follow_the_scale_factor() {
    let mut renderer = boxes();
    renderer.resize_display(64, 64, 2.0);
    let style = renderer.selection_outline().style;
    assert_eq!((style.selection_width, style.hover_width), (4.0, 2.0));
}

#[test]
fn hover_ring_shows_only_while_the_pointer_rests_without_a_drag() {
    let mut renderer = boxes();
    assert_eq!(kinds(&renderer), [OutlineKind::Selected, OutlineKind::Active]);

    assert!(renderer.hover_gizmo(32.0, 32.0), "a moved pointer needs a frame");
    assert!(!renderer.hover_gizmo(32.0, 32.0), "a resting pointer needs none");
    assert_eq!(
        kinds(&renderer),
        [OutlineKind::Hovered, OutlineKind::Selected, OutlineKind::Active]
    );

    renderer.orbit_view(4.0, 0.0);
    assert_eq!(kinds(&renderer), [OutlineKind::Selected, OutlineKind::Active]);
    renderer.hover_gizmo(32.0, 32.0);
    assert_eq!(kinds(&renderer)[0], OutlineKind::Hovered);

    assert!(renderer.begin_gizmo_drag(GizmoAxis::X, 32.0, 32.0, NodePose3D::IDENTITY));
    assert_eq!(kinds(&renderer), [OutlineKind::Selected, OutlineKind::Active]);
    renderer.end_gizmo_drag();
    assert_eq!(kinds(&renderer)[0], OutlineKind::Hovered);
}

#[test]
fn a_selected_node_under_the_pointer_takes_no_hover_ring() {
    let mut renderer = boxes();
    renderer.set_selection(&["hovered".to_string()]);
    renderer.hover_gizmo(32.0, 32.0);
    assert_eq!(kinds(&renderer), [OutlineKind::Active]);
}

#[test]
fn the_runtime_surface_rings_nothing() {
    let mut renderer = boxes();
    renderer.publish_selection_outline(false);
    assert!(renderer.app.world.resource::<SelectionOutline>().shapes.is_empty());
    renderer.publish_selection_outline(true);
    assert_eq!(renderer.app.world.resource::<SelectionOutline>().shapes.len(), 2);
}
