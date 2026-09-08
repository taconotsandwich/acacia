use crate::batch::UiCanvasDrawEntry;
use crate::layer::UiLayerPlan;

pub(super) struct LayerSurface {
    pub bounds: [f32; 4],
    pub content: (u32, u32),
    pub surface: (u32, u32),
    pub scale: [f32; 2],
}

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

pub(super) fn fit(
    bounds: [f32; 4],
    visible: Option<[f32; 4]>,
    clip: Option<[f32; 4]>,
    reach: f32,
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
    let bounds = region.map(|value| value as f32);
    let limit = limit.max(1);
    let scale = (f64::from(limit) / region[2].max(region[3]).max(1.0)).min(1.0);
    let content = (
        (region[2] * scale).ceil().max(1.0).min(f64::from(limit)) as u32,
        (region[3] * scale).ceil().max(1.0).min(f64::from(limit)) as u32,
    );
    let padded = super::plan::padded_surface_size(content.0, content.1);
    Some(LayerSurface {
        bounds,
        content,
        surface: (padded.0.min(limit), padded.1.min(limit)),
        scale: [
            if region[2] > 0.0 {
                (f64::from(content.0) / region[2]) as f32
            } else {
                1.0
            },
            if region[3] > 0.0 {
                (f64::from(content.1) / region[3]) as f32
            } else {
                1.0
            },
        ],
    })
}
