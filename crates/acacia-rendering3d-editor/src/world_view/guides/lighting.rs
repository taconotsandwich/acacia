//! The baked lighting guides: reflection probe influence, probe volume
//! grids with their baked samples, and the active mesh's lightmap texel
//! density.

use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use acacia_ecs::{Active, Entity, WorldTransform3D};
use acacia_editor_host::world_view::extensions::WorldViewGuidePainter;
use acacia_editor_host::world_view::geometry;
use acacia_editor_theme::viewport::rgba_u8;
use acacia_light3d::{ProbeVolume, ProbeVolumeData, ReflectionProbe, ReflectionProbeInfluence};
use acacia_render3d::{MeshFilter, MeshRenderer};
use glam::Vec3;

use super::GuideView;

pub(super) fn draw_baked_lighting_guides(guide: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    let world = guide.world;
    world.query_each::<(&ReflectionProbe, &WorldTransform3D, Entity), Active, ()>(|(probe, transform, entity)| {
        let color = guide.color(entity);
        let center = transform.position().to_glam() + transform.rotation().to_glam() * probe.center().to_glam();
        let mut segment = |from, to| painter.segment_3d(from, to, color);
        match probe.influence() {
            ReflectionProbeInfluence::Box => geometry::wire_box(
                center,
                transform.rotation().to_glam(),
                probe.size().to_glam(),
                &mut segment,
            ),
            ReflectionProbeInfluence::Sphere => geometry::wire_sphere(center, probe.radius(), &mut segment),
        }
        if guide.selected(entity) {
            let blend = probe.blend_distance().max(0.0);
            match probe.influence() {
                ReflectionProbeInfluence::Box => geometry::wire_box(
                    center,
                    transform.rotation().to_glam(),
                    (probe.size().to_glam() - Vec3::splat(blend * 2.0)).max(Vector3::ZERO.to_glam()),
                    &mut segment,
                ),
                ReflectionProbeInfluence::Sphere => {
                    geometry::wire_sphere(center, (probe.radius() - blend).max(0.0), &mut segment)
                }
            }
        }
    });
    world.query_each::<(&ProbeVolume, &WorldTransform3D, Entity), Active, ()>(|(volume, transform, entity)| {
        if !acacia_light3d::engine::probe_volume_is_valid(volume) {
            return;
        }
        let color = guide.color(entity);
        let size = volume.size().to_glam();
        geometry::wire_box(
            transform.position().to_glam(),
            transform.rotation().to_glam(),
            size,
            &mut |from, to| painter.segment_3d(from, to, color),
        );
        if !guide.selected(entity) {
            return;
        }
        let counts = volume.probe_counts();
        let half = size * 0.5;
        for axis in 0..3 {
            let u = (axis + 1) % 3;
            let v = (axis + 2) % 3;
            for row in 0..counts[u] {
                for edge in [0, counts[v] - 1] {
                    let mut from = -half;
                    from[u] += size[u] * row as f32 / (counts[u] - 1) as f32;
                    from[v] += size[v] * edge as f32 / (counts[v] - 1) as f32;
                    let mut to = from;
                    to[axis] = half[axis];
                    painter.segment_3d(
                        transform.position().to_glam() + transform.rotation().to_glam() * from,
                        transform.position().to_glam() + transform.rotation().to_glam() * to,
                        color,
                    );
                }
            }
        }
        if let Some(data) = crate::lighting::baked_data::<ProbeVolumeData>(world, entity, ProbeVolumeData::baked_path)
            .filter(|data| data.counts() == counts)
        {
            let total = acacia_light3d::engine::probe_volume_data_probe_count(&data);
            let stride = total.div_ceil(512).max(1);
            for index in (0..total).step_by(stride) {
                let Some(sample) = acacia_light3d::engine::probe_volume_data_sample(&data, index) else {
                    continue;
                };
                let x = index as u32 % counts[0];
                let y = index as u32 / counts[0] % counts[1];
                let z = index as u32 / (counts[0] * counts[1]);
                let local = (-half)
                    + size
                        * Vec3::new(
                            x as f32 / (counts[0] - 1) as f32,
                            y as f32 / (counts[1] - 1) as f32,
                            z as f32 / (counts[2] - 1) as f32,
                        );
                let center = transform.position().to_glam() + transform.rotation().to_glam() * local;
                let color = if sample.validity > 0.0 {
                    rgba_u8(guide.palette.ok)
                } else {
                    rgba_u8(guide.palette.danger)
                };
                let radius = (volume.spacing() * 0.08).min(0.12);
                for axis in Vec3::AXES {
                    painter.segment_3d(center - axis * radius, center + axis * radius, color);
                }
            }
        }
    });
    draw_texel_density(guide, painter);
}

fn draw_texel_density(guide: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    let world = guide.world;
    let Some(settings) = world
        .get_resource::<crate::lighting::LightingGuideView>()
        .filter(|settings| settings.density)
    else {
        return;
    };
    let Some(entity) = guide.active() else {
        return;
    };
    let Some(renderer) = world.get_component::<MeshRenderer>(entity) else {
        return;
    };
    let Some(filter) = world.get_component::<MeshFilter>(entity) else {
        return;
    };
    let Some(mesh) = acacia_render3d::engine::mesh_filter_handle(&filter).get() else {
        return;
    };
    let Some(transform) = world.get_component::<WorldTransform3D>(entity) else {
        return;
    };
    let matrix = glam::Affine3A::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    );
    let Ok(density) = acacia_lightbake::lightmap_density(
        &mesh,
        matrix,
        settings.profile.lightmap_texels_per_unit as f32 * renderer.lightmap_scale(),
        settings.profile.lightmap_max_size,
    ) else {
        return;
    };
    let ratio = density.actual_texels_per_unit / density.requested_texels_per_unit;
    let color = if ratio < 0.9 {
        rgba_u8(guide.palette.danger)
    } else if ratio > 1.1 {
        rgba_u8(guide.palette.info)
    } else {
        rgba_u8(guide.palette.ok)
    };
    let positions = acacia_mesh::engine::positions(&mesh);
    let raw_indices = acacia_mesh::engine::indices(&mesh);
    let indices = if raw_indices.is_empty() {
        (0..positions.len() as u32).collect()
    } else {
        raw_indices.to_vec()
    };
    let triangles = indices.as_chunks::<3>().0;
    let stride = triangles.len().div_ceil(4096).max(1);
    for triangle in triangles.iter().step_by(stride) {
        let points = triangle.map(|index| matrix.transform_point3(Vec3::from_array(positions[index as usize])));
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            painter.segment_3d(points[a], points[b], color);
        }
    }
}
