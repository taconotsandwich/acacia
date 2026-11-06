//! Where a batch's canvas units land on the pixels it is drawn into.

use acacia_ecs::World;
use acacia_window::{PRIMARY_WINDOW_ID, WindowId, WindowState, Windows};

use crate::UiPixelGrid;
use crate::batch::{
    UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList, UiWorldSpaceDrawList,
};
use crate::layer::{UiLayerPlan, UiLayerStep, ui_canvas_steps, ui_layer_plan, ui_layer_steps};

/// The grid each batch of the frame is drawn onto, by batch index.
///
/// A screen canvas is drawn across its window, or into the rectangle a
/// camera or a preview gives it, at however many pixels that holds per
/// layout pixel -- a whole number only at a whole scale factor. An isolated
/// layer is drawn into a surface of its own instead, on that surface's grid.
/// The steps walked are the ones the render graph draws, so a batch is put
/// on the grid of the attachment it lands in. A backdrop draws again what
/// came before it, which keeps the grid it was first drawn on. World canvases
/// retain canvas units here; text then uses its projected grid when eligible.
pub(super) fn batch_pixel_grids_into(
    world: &World,
    draw_list: &UiDrawList,
    plans: &[UiLayerPlan],
    grids: &mut Vec<UiPixelGrid>,
) {
    grids.clear();
    grids.resize(draw_list.batches.len(), UiPixelGrid::CANVAS);
    let overlay = world.get_resource::<UiOverlayDrawList>();
    let screen_camera = world.get_resource::<UiScreenCameraDrawList>();
    let entries = overlay
        .iter()
        .flat_map(|list| &list.entries)
        .chain(screen_camera.iter().flat_map(|list| &list.entries));
    for entry in entries {
        let Some(grid) = canvas_grid(world, entry) else {
            continue;
        };
        let start = entry.batch_start.min(grids.len());
        let end = start.saturating_add(entry.batch_count).min(grids.len());
        let steps = ui_canvas_steps(&draw_list.layers, plans, start..end, entry.id());
        place(grids, draw_list, plans, steps, grid);
    }
}

pub(super) fn place_text_grids(world: &World, grids: &mut [UiPixelGrid]) {
    // Baselines belong to the final target's rows, including when a layer
    // must rasterize at reduced density to fit the attachment limit.
    let mut put = |entry: &UiCanvasDrawEntry, grid: UiPixelGrid| {
        let start = entry.batch_start.min(grids.len());
        let end = start.saturating_add(entry.batch_count).min(grids.len());
        grids[start..end].fill(grid);
    };
    let overlay = world.get_resource::<UiOverlayDrawList>();
    let camera = world.get_resource::<UiScreenCameraDrawList>();
    for entry in overlay
        .iter()
        .flat_map(|list| &list.entries)
        .chain(camera.iter().flat_map(|list| &list.entries))
    {
        if let Some(grid) = canvas_grid(world, entry) {
            put(entry, grid);
        }
    }
    if let Some(list) = world.get_resource::<UiWorldSpaceDrawList>() {
        for entry in &list.entries {
            let Some(grid) = crate::renderer::world_ui_pixel_grid(world, entry) else {
                continue;
            };
            put(entry, grid);
        }
    }
}

fn place(
    grids: &mut [UiPixelGrid],
    draw_list: &UiDrawList,
    plans: &[UiLayerPlan],
    steps: Vec<UiLayerStep>,
    grid: UiPixelGrid,
) {
    for step in steps {
        match step {
            UiLayerStep::Batches(range) => {
                let end = range.end.min(grids.len());
                grids[range.start.min(end)..end].fill(grid);
            }
            UiLayerStep::Composite(layer) => {
                let Some((_, plan)) = ui_layer_plan(plans, layer) else {
                    continue;
                };
                if plan.backdrop {
                    continue;
                }
                let steps = ui_layer_steps(&draw_list.layers, plans, layer);
                place(grids, draw_list, plans, steps, plan.surface_grid());
            }
        }
    }
}

/// The grid a screen canvas's own batches are drawn onto: its layout size
/// stretched across its rectangle, or across its whole window without one.
pub(super) fn canvas_grid(world: &World, entry: &UiCanvasDrawEntry) -> Option<UiPixelGrid> {
    let (offset, pixels) = match entry.screen_rect {
        Some([x, y, width, height]) => (
            [x as f32, y as f32],
            [(width as f32).max(1.0), (height as f32).max(1.0)],
        ),
        None => ([0.0; 2], window_pixels(world, entry.target_window)?),
    };
    let [width, height] = entry.layout_size.map(|extent| extent.max(1.0));
    Some(UiPixelGrid {
        scale: [pixels[0] / width, pixels[1] / height],
        offset,
    })
}

/// A window's size in physical pixels, read from where layout reads it.
fn window_pixels(world: &World, window: WindowId) -> Option<[f32; 2]> {
    let pixels = |state: &WindowState| [state.width as f32, state.height as f32];
    if window == PRIMARY_WINDOW_ID {
        if let Some(state) = world.get_resource::<WindowState>() {
            return Some(pixels(&state));
        }
    }
    let windows = world.get_resource::<Windows>()?;
    windows.get(window).map(pixels)
}
