use super::*;

use acacia_window::WindowState;

/// The grids of `draw_list`'s batches, with every canvas in `world` drawing
/// it and its isolated layers planned the way the frame plans them.
fn grids_of(mut world: World, draw_list: UiDrawList) -> Vec<PixelGrid> {
    world.insert_resource(draw_list);
    let plans = ui_frame_layer_plans(&world);
    let mut grids = Vec::new();
    batch_pixel_grids_into(&world, &world.resource::<UiDrawList>(), &plans, &mut grids);
    grids
}

fn window_at(scale_factor: f64) -> World {
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 80,
        height: 80,
        scale_factor,
        ..Default::default()
    });
    world
}

fn overlay_of(entry: UiCanvasDrawEntry) -> UiOverlayDrawList {
    let mut overlay = UiOverlayDrawList::new();
    overlay.entries.push(entry);
    overlay
}

fn batches(count: usize) -> UiDrawList {
    let mut draw_list = UiDrawList::new();
    draw_list.batches = (0..count).map(|_| image_batch("hero", 0, 1)).collect();
    draw_list
}

/// A window at 1.25 lays its canvas out at 64 layout pixels across its
/// 80, so each layout pixel is a pixel and a quarter of it.
#[test]
fn a_canvas_on_a_window_at_a_fractional_scale_is_on_the_windows_grid() {
    let mut world = window_at(1.25);
    world.insert_resource(overlay_of(UiCanvasDrawEntry {
        layout_size: [64.0, 64.0],
        batch_count: 1,
        ..entry_with_view(0)
    }));
    let window = PixelGrid {
        scale: [1.25; 2],
        offset: [0.0; 2],
    };
    assert_eq!(grids_of(world, batches(1)), vec![window]);
}

/// A canvas a camera or a preview puts in a rectangle of the window is
/// stretched across that rectangle instead, from its corner.
#[test]
fn a_canvas_in_a_rectangle_is_on_the_rectangles_grid() {
    let mut world = World::new();
    world.insert_resource(overlay_of(UiCanvasDrawEntry {
        layout_size: [50.0, 25.0],
        screen_rect: Some([8, 4, 100, 50]),
        batch_count: 1,
        ..entry_with_view(0)
    }));
    let rectangle = PixelGrid {
        scale: [2.0; 2],
        offset: [8.0, 4.0],
    };
    assert_eq!(grids_of(world, batches(1)), vec![rectangle]);
}

/// An isolated layer is drawn into a surface of its own, a pixel to a layout
/// pixel from the layer's corner, whatever the window's scale. The batches
/// either side of it are drawn on the window.
#[test]
fn a_batch_in_an_isolated_layer_is_on_its_surfaces_grid() {
    let mut world = window_at(1.25);
    world.insert_resource(overlay_of(UiCanvasDrawEntry {
        layout_size: [64.0, 64.0],
        batch_count: 3,
        ..entry_with_view(0)
    }));
    let mut draw_list = batches(3);
    let layer = draw_list.layers.open(crate::UiLayerId::ROOT, 1, 0.0);
    draw_list.layers.grow(layer, [2.5, 0.0, 20.0, 20.0]);
    draw_list.layers.close(layer, 2);
    let window = PixelGrid {
        scale: [1.25; 2],
        offset: [0.0; 2],
    };
    let surface = PixelGrid {
        scale: [1.0; 2],
        offset: [-2.5, 0.0],
    };
    assert_eq!(grids_of(world, draw_list), vec![window, surface, window]);
}

/// A world-space canvas is seen through a camera, which puts it on no grid,
/// so its batches stay in canvas units.
#[test]
fn a_world_space_canvas_stays_in_canvas_units() {
    let mut world = window_at(1.25);
    let mut world_space = UiWorldSpaceDrawList::new();
    world_space.entries.push(UiCanvasDrawEntry {
        layout_size: [64.0, 64.0],
        batch_count: 1,
        ..entry_with_view(0)
    });
    world.insert_resource(world_space);
    assert_eq!(grids_of(world, batches(1)), vec![PixelGrid::CANVAS]);
}
