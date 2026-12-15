use super::*;
/// Apply a line's one vertical correction after layout, canvas offsets,
/// transforms and the attachment scale are all known. Cached geometry stays
/// logical, so moving a window or canvas cannot reuse an old correction.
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
    let world_entries = world.get_resource::<UIWorldSpaceDrawList>();
    for (index, batch) in draw_list.batches.iter().enumerate() {
        // A tilted or perspective world plane must also opt out inside an
        // isolated layer, whose own orthographic projection hides that tilt.
        if world_entries.as_ref().is_some_and(|list| {
            list.entries.iter().any(|entry| {
                index >= entry.batch_start
                    && index < entry.batch_start.saturating_add(entry.batch_count)
                    && crate::renderer::world_ui_pixel_grid(world, entry).is_none()
            })
        }) {
            continue;
        }
        let grid = scratch.pixel_grids.get(index).copied().unwrap_or(UIPixelGrid::CANVAS);
        let Some(grid) = grid
            .through(batch.transform)
            .and_then(crate::pixel_grid::uniform_pixel_grid)
        else {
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
                    if let Some(&baseline) = draw_list.rect_baselines.get(&index) {
                        instance.position[1] += baseline_offset(baseline);
                    }
                }
            }
            _ => {}
        }
    }
}
