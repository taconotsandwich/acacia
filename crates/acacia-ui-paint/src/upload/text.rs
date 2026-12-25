use acacia_ui_api::UIImageSampler;

use super::*;

/// The grid batch `index` of `draw_list` lands on once its own transform is
/// applied, or `None` when that transform turns, skews or stretches it
/// unevenly, or it lies on a world plane tilted away from the view: then no
/// row of pixels runs along its instances.
pub(super) fn batch_pixel_grid(
    world: &World,
    draw_list: &UIDrawList,
    pixel_grids: &[UIPixelGrid],
    index: usize,
) -> Option<UIPixelGrid> {
    // A tilted or perspective world plane must also opt out inside an
    // isolated layer, whose own orthographic projection hides that tilt.
    if world.get_resource::<UIWorldSpaceDrawList>().is_some_and(|list| {
        list.entries.iter().any(|entry| {
            index >= entry.batch_start
                && index < entry.batch_start.saturating_add(entry.batch_count)
                && crate::renderer::world_ui_pixel_grid(world, entry).is_none()
        })
    }) {
        return None;
    }
    let batch = draw_list.batches.get(index)?;
    pixel_grids
        .get(index)
        .copied()
        .unwrap_or(UIPixelGrid::CANVAS)
        .through(batch.transform)
        .and_then(crate::pixel_grid::uniform_pixel_grid)
}

/// Apply a line's one vertical correction after layout, canvas offsets,
/// transforms and the attachment scale are all known, and put every other
/// rectangle's edges on whole pixels. Cached geometry stays logical, so
/// moving a window or canvas cannot reuse an old correction.
///
/// A box's edges can fall between pixels; this is where its background and
/// border land on the pixels they are drawn into, each edge on the nearest
/// pixel edge, so boxes that meet in layout meet on one pixel edge. A
/// rectangle that belongs to a line of text -- a caret, a selection, a rule --
/// takes the line's correction instead and keeps its place along the line,
/// as the glyphs do.
pub(super) fn resolve_text_instances_into(world: &World, draw_list: &UIDrawList, scratch: &mut UIGpuUploadScratch) {
    scratch.resolved_text_instances.clear();
    scratch
        .resolved_text_instances
        .extend(draw_list.text_instances.iter().enumerate().map(|(index, &inst)| {
            let sdf_px_range = draw_list.text_sdf_ranges.get(&index).copied().unwrap_or(0.0);
            UITextGpuInstance::from_text(inst, sdf_px_range)
        }));
    scratch.resolved_rect_instances.clear();
    scratch.resolved_rect_instances.extend(
        draw_list
            .rect_instances
            .iter()
            .enumerate()
            .map(|(index, &rect)| UIRectGpuInstance::from_rect(rect, draw_list.rect_borders.get(&index))),
    );
    scratch.resolved_shadow_instances.clear();
    scratch.resolved_shadow_instances.extend(
        draw_list
            .shadow_instances
            .iter()
            .enumerate()
            .map(|(index, &shadow)| UIShadowGpuInstance::from_shadow(shadow, draw_list.shadow_extras.get(&index))),
    );
    for (index, batch) in draw_list.batches.iter().enumerate() {
        let Some(grid) = batch_pixel_grid(world, draw_list, &scratch.pixel_grids, index) else {
            continue;
        };
        let start = batch.instance_start as usize;
        let end = start.saturating_add(batch.instance_count as usize);
        let baseline_offset = |baseline: f32| {
            let physical = baseline * grid.scale[1] + grid.offset[1];
            (physical.round() - physical) / grid.scale[1]
        };
        match batch.kind {
            BatchKind::Text => {
                let pixelated = batch.image_sampler == UIImageSampler::Pixelated;
                let end = end.min(scratch.resolved_text_instances.len());
                for (index, instance) in scratch
                    .resolved_text_instances
                    .iter_mut()
                    .enumerate()
                    .take(end)
                    .skip(start.min(end))
                {
                    if instance.sdf_params[0] > 0.0 {
                        continue;
                    }
                    if let Some(&baseline) = draw_list.text_baselines.get(&index) {
                        instance.position[1] += baseline_offset(baseline);
                    }
                    if pixelated {
                        let physical_x = instance.position[0] * grid.scale[0] + grid.offset[0];
                        instance.position[0] += (physical_x.round() - physical_x) / grid.scale[0];
                    }
                }
            }
            BatchKind::Rect => {
                let end = end.min(scratch.resolved_rect_instances.len());
                for (index, instance) in scratch
                    .resolved_rect_instances
                    .iter_mut()
                    .enumerate()
                    .take(end)
                    .skip(start.min(end))
                {
                    match draw_list.rect_baselines.get(&index) {
                        Some(&baseline) => instance.position[1] += baseline_offset(baseline),
                        None => grid.snap_box(&mut instance.position, &mut instance.size),
                    }
                }
            }
            _ => {}
        }
    }
}
