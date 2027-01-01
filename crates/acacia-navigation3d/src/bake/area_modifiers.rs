use super::{AreaModifierShape, BakeAreaModifier, Vec3, voxelize::CompactHeightfield};
use acacia_core::engine::ToGlam;

pub(crate) fn apply_area_modifiers(compact: &mut CompactHeightfield, modifiers: &[BakeAreaModifier]) {
    if modifiers.is_empty() {
        return;
    }

    for z in 0..compact.height {
        for x in 0..compact.width {
            let (first, count) = compact.column(x, z);
            for offset in 0..count {
                let span_index = (first + offset) as usize;
                let Some(span) = compact.spans.get(span_index).copied() else {
                    continue;
                };
                if span.area == acacia_navigation::area::AREA_NOT_WALKABLE {
                    continue;
                }

                let world = Vec3::new(
                    compact.bmin.x + (x as f32 + 0.5) * compact.cs,
                    compact.bmin.y + span.y as f32 * compact.ch,
                    compact.bmin.z + (z as f32 + 0.5) * compact.cs,
                );
                if let Some(modifier) = modifiers
                    .iter()
                    .find(|modifier| point_in_area_modifier(world, modifier))
                    && let Some(span) = compact.spans.get_mut(span_index)
                {
                    span.area = modifier.area.0;
                }
            }
        }
    }
}

fn point_in_area_modifier(point: Vec3, modifier: &BakeAreaModifier) -> bool {
    match modifier.shape {
        AreaModifierShape::Box { half_extents } => {
            let local = modifier.transform_rot.inverse().to_glam() * (point - modifier.transform_pos.to_glam());
            local.x.abs() <= half_extents.x.max(0.0)
                && local.y.abs() <= half_extents.y.max(0.0)
                && local.z.abs() <= half_extents.z.max(0.0)
        }
        AreaModifierShape::Sphere { radius } => {
            point.distance_squared(modifier.transform_pos.to_glam()) <= radius.max(0.0).powi(2)
        }
    }
}
