//! Every contributor that paints the World View draws in the colors of the
//! one `ViewportPalette`: the canvas the editor cameras clear to, the 2D
//! grid and the CPU 2D gizmo, the transform gizmo, the selection outline,
//! the icons, the light handles, the orientation widget, the box selection
//! marquee, and the extensions, which are handed the palette to draw with.

use acacia_core::engine::ToGlam;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use acacia_core::{Color, Rect, Vector2};
use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewExtension, WorldViewGuidePainter};
use acacia_editor_theme::Rgba8;
use acacia_editor_theme::viewport::{
    GIZMO_DELTA_SECTOR_ALPHA, GIZMO_DRAG_GHOST_ALPHA, GIZMO_DRAG_GUIDE_ALPHA, GIZMO_HOVER_WHITE_MIX,
    GIZMO_LOCKED_ALPHA, GIZMO_PLANE_FILL_ALPHA, GIZMO_RECT_BORDER_ALPHA, GIZMO_SCREEN_RING_ALPHA,
    GIZMO_UNIFORM_CUBE_ALPHA, GRID_AXIS_ALPHA, GRID_MINOR_ALPHA, ViewportPalette, rgba_f32, rgba_u8, with_alpha,
};
use acacia_light3d::PointLight3D;
use acacia_node::NodeComponentRegistry;

use super::*;
use crate::viewport::box_select::MARQUEE_FILL_ALPHA;
use crate::viewport::camera::{EDITOR_CAMERA_CLEAR_COLOR, RenderSurface, editor_camera_3d_clear_color};
use crate::viewport::drawing::{OverlayMarks, draw_editor_2d_grid};
use crate::viewport::gizmo2d::{EDITOR_GIZMO_2D_ORIGIN, EDITOR_GIZMO_2D_X, EDITOR_GIZMO_2D_Y, EDITOR_GIZMO_2D_Z};
use crate::viewport::selection_outline::{HOVER_RING_ALPHA, SELECTED_RING_ALPHA};

const WIDTH: u32 = 512;
const HEIGHT: u32 = 384;

/// The pixel `color` paints over an empty one.
fn over_nothing(color: Rgba8) -> [u8; 4] {
    let mut marks = OverlayMarks::new(1, 1);
    marks.line((0, 0), (0, 0), rgba_u8(color));
    let mut pixel = vec![0; 4];
    marks.paint(&mut pixel, None);
    [pixel[0], pixel[1], pixel[2], pixel[3]]
}

/// The colors `draw` paints over an empty frame.
fn painted(draw: impl FnOnce(&mut OverlayMarks)) -> HashSet<[u8; 4]> {
    let mut marks = OverlayMarks::new(WIDTH, HEIGHT);
    draw(&mut marks);
    let mut frame = vec![0; (WIDTH * HEIGHT * 4) as usize];
    marks.paint(&mut frame, None);
    frame
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| **pixel != [0; 4])
        .copied()
        .collect()
}

/// An extension that keeps the palette each guide pass hands it.
struct PaletteProbe(Arc<Mutex<Vec<ViewportPalette>>>);

impl WorldViewExtension for PaletteProbe {
    fn draw_guides(&self, context: &WorldViewContext<'_>, _painter: &mut dyn WorldViewGuidePainter) {
        self.0.lock().unwrap().push(context.info.palette);
    }
}

/// A 3D view looking down -Z at a selected point light at the origin, with
/// an extension that keeps the palette it is handed.
fn lit_view() -> (ViewportRenderer, Arc<Mutex<Vec<ViewportPalette>>>) {
    let mut renderer = ViewportRenderer::new_without_gpu(WIDTH, HEIGHT);
    install_test_view_3d(&mut renderer, Some((Vec3::splat(-0.5), Vec3::splat(0.5))), 0);
    renderer.app.world.register_component::<PointLight3D>("PointLight3D");
    let mut registry = renderer
        .app
        .world
        .get_resource_mut::<NodeComponentRegistry>()
        .expect("the World View loads nodes");
    if registry.get_by_name("PointLight3D").is_none() {
        acacia_light3d::register_point_light_descriptor(&mut registry);
    }
    renderer.editor_camera.frame(Vec3::ZERO, 5.0);
    renderer.editor_camera.set_angles(std::f32::consts::PI, 0.0);
    let lamp = renderer.app.world.spawn();
    renderer.app.world.add_component(lamp, at(Vec3::ZERO));
    renderer
        .app
        .world
        .add_component(lamp, PointLight3D::default().with_range(2.0).unwrap());
    renderer.entity_to_node.insert(lamp, "lamp".to_owned());
    renderer.set_selection(&["lamp".to_owned()]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    renderer.extensions.push(Box::new(PaletteProbe(Arc::clone(&seen))));
    (renderer, seen)
}

#[test]
fn every_world_view_contributor_draws_from_the_viewport_palette() {
    let palette = ViewportPalette::from_theme();
    let entries = [
        palette.axis_x,
        palette.axis_y,
        palette.axis_z,
        palette.text,
        palette.text_2,
        palette.text_3,
        palette.accent,
        palette.ok,
        palette.warn,
        palette.danger,
        palette.info,
        palette.bg_canvas,
    ];
    for (index, entry) in entries.iter().enumerate() {
        assert!(
            !entries[index + 1..].contains(entry),
            "each palette entry names one color, so a drawn color tells which entry drew it: {entry:?}"
        );
    }

    // The canvas the editor cameras clear to.
    assert_eq!(EDITOR_CAMERA_CLEAR_COLOR, rgba_f32(palette.bg_canvas));
    // The 3D camera decodes its color, and the grid that fades into the canvas
    // draws the palette's numbers as linear light.
    let [red, green, blue, alpha] = editor_camera_3d_clear_color();
    let light = Color::new(red, green, blue, alpha).to_linear();
    assert!(
        light.to_glam().abs_diff_eq(rgba_f32(palette.bg_canvas).into(), 1e-6),
        "{light}"
    );

    // The 2D grid: a minor line in the text color and the world's axes in
    // their axis colors, each read where no other line crosses it.
    let mut grid = vec![0_u8; 200 * 200 * 4];
    draw_editor_2d_grid(
        &mut grid,
        200,
        200,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
        1.0,
        None,
    );
    let grid_pixel = |x: usize, y: usize| {
        let at = (y * 200 + x) * 4;
        [grid[at], grid[at + 1], grid[at + 2], grid[at + 3]]
    };
    assert_eq!(
        grid_pixel(50, 10),
        over_nothing(with_alpha(palette.text, GRID_MINOR_ALPHA))
    );
    assert_eq!(
        grid_pixel(100, 10),
        over_nothing(with_alpha(palette.axis_y, GRID_AXIS_ALPHA))
    );
    assert_eq!(
        grid_pixel(10, 100),
        over_nothing(with_alpha(palette.axis_x, GRID_AXIS_ALPHA))
    );

    // Zoomed-in 1/PPU pixel grid uses only theme tokens too.
    let mut pixel_grid = vec![0_u8; 160 * 160 * 4];
    draw_editor_2d_grid(
        &mut pixel_grid,
        160,
        160,
        Rect::from_min_max(Vector2::splat(-1.0), Vector2::splat(1.0)),
        1.0,
        Some(8.0),
    );
    let allowed = HashSet::from([
        [0, 0, 0, 0],
        over_nothing(with_alpha(palette.text, GRID_MINOR_ALPHA)),
        over_nothing(with_alpha(
            palette.text,
            acacia_editor_theme::viewport::GRID_2D_MAJOR_ALPHA,
        )),
        over_nothing(with_alpha(palette.axis_x, GRID_AXIS_ALPHA)),
        over_nothing(with_alpha(palette.axis_y, GRID_AXIS_ALPHA)),
    ]);
    // Sample vertical lines on row y = 5 (no horizontal grid line at y = 5 since lines are every 10px).
    for x in 0..160 {
        let at = (5 * 160 + x) * 4;
        let px = [
            pixel_grid[at],
            pixel_grid[at + 1],
            pixel_grid[at + 2],
            pixel_grid[at + 3],
        ];
        assert!(allowed.contains(&px), "unexpected pixel-grid color at x={x}: {px:?}");
    }

    // The 2D gizmo the CPU draws while the GPU is not ready.
    assert_eq!(
        [
            EDITOR_GIZMO_2D_X,
            EDITOR_GIZMO_2D_Y,
            EDITOR_GIZMO_2D_Z,
            EDITOR_GIZMO_2D_ORIGIN
        ],
        [
            rgba_u8(palette.axis_x),
            rgba_u8(palette.axis_y),
            rgba_u8(palette.axis_z),
            rgba_u8(palette.text)
        ]
    );

    // The transform gizmo, each part in its token at its opacity; built from
    // the theme's palette, it is the gizmo's own default.
    let gizmo = crate::viewport::gizmo::transform_gizmo_palette(&palette);
    let color = |token: Rgba8, alpha: f32| {
        let [red, green, blue, _] = rgba_f32(token);
        Color::new(red, green, blue, alpha)
    };
    assert_eq!(gizmo.axis_x, color(palette.axis_x, 1.0));
    assert_eq!(gizmo.axis_y, color(palette.axis_y, 1.0));
    assert_eq!(gizmo.axis_z, color(palette.axis_z, 1.0));
    assert_eq!(gizmo.plane_xy, color(palette.axis_z, GIZMO_PLANE_FILL_ALPHA));
    assert_eq!(gizmo.plane_xz, color(palette.axis_y, GIZMO_PLANE_FILL_ALPHA));
    assert_eq!(gizmo.plane_yz, color(palette.axis_x, GIZMO_PLANE_FILL_ALPHA));
    assert_eq!(gizmo.screen_ring, color(palette.text_2, GIZMO_SCREEN_RING_ALPHA));
    assert_eq!(gizmo.uniform_cube, color(palette.text, GIZMO_UNIFORM_CUBE_ALPHA));
    assert_eq!(gizmo.rect_border, color(palette.accent, GIZMO_RECT_BORDER_ALPHA));
    assert_eq!(gizmo.active, color(palette.text, 1.0));
    assert_eq!(gizmo.locked, color(palette.text_3, GIZMO_LOCKED_ALPHA));
    assert_eq!(gizmo.ghost, color(palette.text, GIZMO_DRAG_GHOST_ALPHA));
    assert_eq!(gizmo.guide, color(palette.text, GIZMO_DRAG_GUIDE_ALPHA));
    assert_eq!(gizmo.delta_fill, color(palette.accent, GIZMO_DELTA_SECTOR_ALPHA));
    assert_eq!(gizmo.hover_white_mix, GIZMO_HOVER_WHITE_MIX);
    assert_eq!(gizmo, acacia_gizmos::TransformGizmoPalette::default());

    let (mut renderer, seen) = lit_view();

    // The selection outline.
    let outline = renderer.selection_outline().style;
    assert_eq!(
        [outline.active, outline.selected, outline.hovered],
        [
            rgba_f32(palette.accent),
            rgba_f32(with_alpha(palette.accent, SELECTED_RING_ALPHA)),
            rgba_f32(with_alpha(palette.text_2, HOVER_RING_ALPHA)),
        ]
    );

    // The selected light's icon and its range handle.
    let accent = HashSet::from([rgba_u8(palette.accent)]);
    assert_eq!(painted(|marks| renderer.draw_gizmo_icons(marks)), accent);
    assert_eq!(painted(|marks| renderer.draw_light_handles(marks)), accent);

    // The orientation widget: its positive discs in the axis colors, lettered
    // in the canvas color.
    let widget = painted(|marks| renderer.draw_orientation_widget(marks));
    for color in [palette.axis_x, palette.axis_y, palette.axis_z, palette.bg_canvas] {
        assert!(widget.contains(&rgba_u8(color)), "the widget draws {color:?}");
    }

    // The box selection marquee: its fill and its ring.
    renderer.set_marquee(Some(Rect::from_min_max(
        Vector2::new(10.0, 20.0),
        Vector2::new(50.0, 60.0),
    )));
    assert_eq!(
        painted(|marks| renderer.draw_marquee(marks)),
        HashSet::from([
            over_nothing(with_alpha(palette.accent, MARQUEE_FILL_ALPHA)),
            rgba_u8(palette.accent),
        ])
    );

    // The extensions, handed the palette with the view's other facts.
    assert_eq!(renderer.extension_info(RenderSurface::Editor).palette, palette);
    renderer.authoring_overlay_marks();
    assert_eq!(*seen.lock().unwrap(), [palette], "one guide pass, one palette");
}
