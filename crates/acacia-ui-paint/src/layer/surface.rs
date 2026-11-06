use crate::UiPixelGrid;
use crate::batch::UiCanvasDrawEntry;
use crate::layer::UiLayerPlan;

pub(super) struct LayerSurface {
    pub bounds: [f32; 4],
    pub content: (u32, u32),
    pub surface: (u32, u32),
    pub scale: [f32; 2],
}

/// How far a bound may sit past a pixel edge and still count as on it, so
/// rounding in the map onto pixels never widens a surface by a pixel.
const ON_EDGE: f64 = 1.0 / 1024.0;

/// Keep the pixels that can reach the parent, including the filter's sampling margin.
pub(super) fn visible_region(
    parent: Option<&UiLayerPlan>,
    canvas: &UiCanvasDrawEntry,
) -> Option<[f32; 4]> {
    Some(parent.map_or(
        [0.0, 0.0, canvas.layout_size[0], canvas.layout_size[1]],
        |plan| plan.bounds,
    ))
}

/// The surface a layer covering `bounds` is drawn into, on `grid`: the
/// pixels of whatever it composites back into.
///
/// The region is widened out to whole pixels of that grid and drawn at its
/// scale, so each pixel of the surface lands on exactly one of the pixels it
/// is composited onto. Only a region larger than the device's texture limit
/// is drawn at less than that.
pub(super) fn fit(
    bounds: [f32; 4],
    visible: Option<[f32; 4]>,
    clip: Option<[f32; 4]>,
    reach: f32,
    grid: UiPixelGrid,
    limit: u32,
) -> Option<LayerSurface> {
    if bounds.iter().any(|value| !value.is_finite()) || bounds[2] < 0.0 || bounds[3] < 0.0 {
        return None;
    }
    let mut region = bounds.map(f64::from);
    for [x, y, width, height] in [visible, clip].into_iter().flatten() {
        if ![x, y, width, height].iter().all(|value| value.is_finite()) {
            continue;
        }
        let margin = f64::from(reach.max(0.0));
        let left = region[0].max(f64::from(x) - margin);
        let top = region[1].max(f64::from(y) - margin);
        let right = (region[0] + region[2]).min(f64::from(x) + f64::from(width) + margin);
        let bottom = (region[1] + region[3]).min(f64::from(y) + f64::from(height) + margin);
        region = [left, top, (right - left).max(0.0), (bottom - top).max(0.0)];
    }
    let usable = grid
        .scale
        .iter()
        .all(|scale| scale.is_finite() && *scale > 0.0)
        && grid.offset.iter().all(|offset| offset.is_finite());
    let grid = if usable { grid } else { UiPixelGrid::CANVAS };
    let mut pixels = [0.0; 2];
    for axis in 0..2 {
        let scale = f64::from(grid.scale[axis]);
        let offset = f64::from(grid.offset[axis]);
        let near = (region[axis] * scale + offset + ON_EDGE).floor();
        let far = ((region[axis] + region[axis + 2]) * scale + offset - ON_EDGE)
            .ceil()
            .max(near);
        region[axis] = (near - offset) / scale;
        region[axis + 2] = (far - near) / scale;
        pixels[axis] = far - near;
    }
    let limit = f64::from(limit.max(1));
    let shrink = (limit / pixels[0].max(pixels[1]).max(1.0)).min(1.0);
    let content = pixels.map(|extent| (extent * shrink).ceil().clamp(1.0, limit));
    let scale = [0, 1].map(|axis| {
        let scale = f64::from(grid.scale[axis]);
        if pixels[axis] > 0.0 {
            (scale * (content[axis] / pixels[axis])) as f32
        } else {
            scale as f32
        }
    });
    let content = (content[0] as u32, content[1] as u32);
    let padded = super::plan::padded_surface_size(content.0, content.1);
    let limit = limit as u32;
    Some(LayerSurface {
        bounds: region.map(|value| value as f32),
        content,
        surface: (padded.0.min(limit), padded.1.min(limit)),
        scale,
    })
}
