use super::*;
use acacia_window::WindowState;

/// The grids of `draw_list`'s batches, with every canvas in `world` drawing
/// it and its isolated layers planned the way the frame plans them.
fn grids_of(mut world: World, draw_list: UIDrawList) -> Vec<UIPixelGrid> {
    world.insert_resource(draw_list);
    let plans = ui_frame_layer_plans(&world);
    let mut grids = Vec::new();
    batch_pixel_grids_into(&world, &world.resource::<UIDrawList>(), &plans, &mut grids);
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

fn overlay_of(entry: UICanvasDrawEntry) -> UIOverlayDrawList {
    let mut overlay = UIOverlayDrawList::new();
    overlay.entries.push(entry);
    overlay
}

fn batches(count: usize) -> UIDrawList {
    let mut draw_list = UIDrawList::new();
    draw_list.batches = (0..count).map(|_| image_batch("hero", 0, 1)).collect();
    draw_list
}

/// A window at 1.25 lays its canvas out at 64 layout pixels across its
/// 80, so each layout pixel is a pixel and a quarter of it.
#[test]
fn a_canvas_on_a_window_at_a_fractional_scale_is_on_the_windows_grid() {
    let mut world = window_at(1.25);
    world.insert_resource(overlay_of(UICanvasDrawEntry {
        layout_size: [64.0, 64.0],
        batch_count: 1,
        ..entry_with_view(0)
    }));
    let window = UIPixelGrid {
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
    world.insert_resource(overlay_of(UICanvasDrawEntry {
        layout_size: [50.0, 25.0],
        screen_rect: Some([8, 4, 100, 50]),
        batch_count: 1,
        ..entry_with_view(0)
    }));
    let rectangle = UIPixelGrid {
        scale: [2.0; 2],
        offset: [8.0, 4.0],
    };
    assert_eq!(grids_of(world, batches(1)), vec![rectangle]);
}

/// An isolated layer is drawn into a surface of its own, on the window's
/// pixels from the pixel the layer's corner falls in: the layer at 2.5
/// layout pixels starts in window pixel 3. The batches either side of it are
/// drawn on the window.
#[test]
fn a_batch_in_an_isolated_layer_is_on_its_surfaces_grid() {
    let mut world = window_at(1.25);
    world.insert_resource(overlay_of(UICanvasDrawEntry {
        layout_size: [64.0, 64.0],
        batch_count: 3,
        ..entry_with_view(0)
    }));
    let mut draw_list = batches(3);
    let layer = draw_list.layers.open(crate::UILayerId::ROOT, 1, 0.0);
    draw_list.layers.grow(layer, [2.5, 0.0, 20.0, 20.0]);
    draw_list.layers.close(layer, 2);
    let window = UIPixelGrid {
        scale: [1.25; 2],
        offset: [0.0; 2],
    };
    let surface = UIPixelGrid {
        scale: [1.25; 2],
        offset: [-3.0, 0.0],
    };
    assert_eq!(grids_of(world, draw_list), vec![window, surface, window]);
}

/// A world-space canvas is seen through a camera, which puts it on no grid,
/// so its batches stay in canvas units.
#[test]
fn a_world_space_canvas_stays_in_canvas_units() {
    let mut world = window_at(1.25);
    let mut world_space = UIWorldSpaceDrawList::new();
    world_space.entries.push(UICanvasDrawEntry {
        layout_size: [64.0, 64.0],
        batch_count: 1,
        ..entry_with_view(0)
    });
    world.insert_resource(world_space);
    assert_eq!(grids_of(world, batches(1)), vec![UIPixelGrid::CANVAS]);
}

/// An isolated layer on a window at twice the scale is drawn into a surface
/// of the window's own pixels, not of layout pixels stretched across them.
/// The plan is made again every frame from the window, so a window moved to
/// a screen at another scale has its surfaces sized for that screen.
#[test]
fn an_isolated_layer_is_sized_in_its_windows_pixels() {
    let mut world = window_at(2.0);
    world.insert_resource(overlay_of(UICanvasDrawEntry {
        layout_size: [40.0, 40.0],
        batch_count: 1,
        ..entry_with_view(0)
    }));
    let mut draw_list = batches(1);
    let layer = draw_list.layers.open(crate::UILayerId::ROOT, 0, 0.0);
    draw_list.layers.grow(layer, [4.0, 6.0, 20.0, 10.0]);
    draw_list.layers.close(layer, 1);
    world.insert_resource(draw_list);

    let plans = ui_frame_layer_plans(&world);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].bounds, [4.0, 6.0, 20.0, 10.0]);
    assert_eq!(plans[0].content, (40, 20), "two pixels to a layout pixel");
    assert_eq!(plans[0].raster_scale, [2.0; 2]);

    if let Some(mut window) = world.get_resource_mut::<WindowState>() {
        window.width = 40;
        window.height = 40;
        window.scale_factor = 1.0;
    }
    let plans = ui_frame_layer_plans(&world);
    assert_eq!(plans[0].content, (20, 10), "the window's new scale");
    assert_eq!(plans[0].raster_scale, [1.0; 2]);
}
