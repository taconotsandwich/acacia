//! Where a batch's canvas units land on the pixels it is drawn into.

use acacia_ecs::World;
use acacia_window::{WindowId, WindowState, Windows, PRIMARY_WINDOW_ID};

use crate::batch::{UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList};
use crate::layer::{ui_canvas_steps, ui_layer_plan, ui_layer_steps, UiLayerPlan, UiLayerStep};

/// How the units of a canvas map onto the pixels of the attachment a batch
/// is drawn into: a scale, then an offset, on each axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PixelGrid {
    pub(super) scale: [f32; 2],
    pub(super) offset: [f32; 2],
}

impl PixelGrid {
    /// The canvas's own units, for a batch no attachment is known to draw.
    pub(super) const CANVAS: Self = Self {
        scale: [1.0; 2],
        offset: [0.0; 2],
    };

    /// The map from a batch's instances onto these pixels, through the
    /// batch's own `transform` first.
    pub(super) fn through(self, transform: Option<[f32; 6]>) -> [f32; 6] {
        let [a, b, c, d, tx, ty] = transform.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let [sx, sy] = self.scale;
        let [ox, oy] = self.offset;
        [sx * a, sy * b, sx * c, sy * d, sx * tx + ox, sy * ty + oy]
    }
}

/// The grid each batch of the frame is drawn onto, by batch index.
///
/// A screen canvas is drawn across its window, or into the rectangle a
/// camera or a preview gives it, at however many pixels that holds per
/// layout pixel -- a whole number only at a whole scale factor. An isolated
/// layer is drawn into a surface of its own instead, at its raster scale
/// from its own corner. The steps walked are the ones the render graph
/// draws, so a batch is put on the grid of the attachment it lands in. A
/// backdrop draws again what came before it, which keeps the grid it was
/// first drawn on. A world-space canvas is seen through a camera, which has
/// no grid to give, and stays in canvas units.
pub(super) fn batch_pixel_grids_into(
    world: &World,
    draw_list: &UiDrawList,
    plans: &[UiLayerPlan],
    grids: &mut Vec<PixelGrid>,
) {
    grids.clear();
    grids.resize(draw_list.batches.len(), PixelGrid::CANVAS);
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

fn place(
    grids: &mut [PixelGrid],
    draw_list: &UiDrawList,
    plans: &[UiLayerPlan],
    steps: Vec<UiLayerStep>,
    grid: PixelGrid,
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
                let [sx, sy] = plan.raster_scale;
                let surface = PixelGrid {
                    scale: plan.raster_scale,
                    offset: [-plan.bounds[0] * sx, -plan.bounds[1] * sy],
                };
                let steps = ui_layer_steps(&draw_list.layers, plans, layer);
                place(grids, draw_list, plans, steps, surface);
            }
        }
    }
}

/// The grid a screen canvas's own batches are drawn onto: its layout size
/// stretched across its rectangle, or across its whole window without one.
fn canvas_grid(world: &World, entry: &UiCanvasDrawEntry) -> Option<PixelGrid> {
    let (offset, pixels) = match entry.screen_rect {
        Some([x, y, width, height]) => (
            [x as f32, y as f32],
            [(width as f32).max(1.0), (height as f32).max(1.0)],
        ),
        None => ([0.0; 2], window_pixels(world, entry.target_window)?),
    };
    let [width, height] = entry.layout_size.map(|extent| extent.max(1.0));
    Some(PixelGrid {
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
