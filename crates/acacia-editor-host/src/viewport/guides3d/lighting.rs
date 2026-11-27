use super::*;
use acacia_light3d::{ProbeVolume, ProbeVolumeData, ReflectionProbe, ReflectionProbeInfluence};
use acacia_render3d::{MeshFilter3D, MeshRenderer3D};

const GUIDE: [u8; 4] = [90, 190, 230, 150];
const SELECTED: [u8; 4] = [130, 225, 255, 255];

impl ViewportRenderer {
    pub(super) fn draw_baked_lighting_guides(&self, marks: &mut OverlayMarks, view: Mat4) {
        let selected = self.selected_entity();
        self.app
            .world
            .query_each::<(&ReflectionProbe, &GlobalTransform3D, acacia_ecs::Entity), Active, ()>(
                |(probe, transform, entity)| {
                    let color = if selected == Some(entity) {
                        SELECTED
                    } else {
                        GUIDE
                    };
                    let center = transform.position + transform.rotation * probe.center;
                    let mut segment =
                        |from, to| self.draw_world_segment(marks, from, to, view, color);
                    match probe.influence {
                        ReflectionProbeInfluence::Box => gizmo_geometry::wire_box(
                            center,
                            transform.rotation,
                            probe.size,
                            &mut segment,
                        ),
                        ReflectionProbeInfluence::Sphere => {
                            gizmo_geometry::wire_sphere(center, probe.radius, &mut segment)
                        }
                    }
                    if selected == Some(entity) {
                        let blend = probe.blend_distance.max(0.0);
                        match probe.influence {
                            ReflectionProbeInfluence::Box => gizmo_geometry::wire_box(
                                center,
                                transform.rotation,
                                (probe.size - Vec3::splat(blend * 2.0)).max(Vec3::ZERO),
                                &mut segment,
                            ),
                            ReflectionProbeInfluence::Sphere => gizmo_geometry::wire_sphere(
                                center,
                                (probe.radius - blend).max(0.0),
                                &mut segment,
                            ),
                        }
                    }
                },
            );
        self.app
            .world
            .query_each::<(&ProbeVolume, &GlobalTransform3D, acacia_ecs::Entity), Active, ()>(
                |(volume, transform, entity)| {
                    if !volume.is_valid() {
                        return;
                    }
                    let color = if selected == Some(entity) {
                        SELECTED
                    } else {
                        GUIDE
                    };
                    gizmo_geometry::wire_box(
                        transform.position,
                        transform.rotation,
                        volume.size,
                        &mut |from, to| self.draw_world_segment(marks, from, to, view, color),
                    );
                    if selected != Some(entity) {
                        return;
                    }
                    let counts = volume.probe_counts();
                    let half = volume.size * 0.5;
                    for axis in 0..3 {
                        let u = (axis + 1) % 3;
                        let v = (axis + 2) % 3;
                        for row in 0..counts[u] {
                            for edge in [0, counts[v] - 1] {
                                let mut from = -half;
                                from[u] += volume.size[u] * row as f32 / (counts[u] - 1) as f32;
                                from[v] += volume.size[v] * edge as f32 / (counts[v] - 1) as f32;
                                let mut to = from;
                                to[axis] = half[axis];
                                self.draw_world_segment(
                                    marks,
                                    transform.position + transform.rotation * from,
                                    transform.position + transform.rotation * to,
                                    view,
                                    color,
                                );
                            }
                        }
                    }
                    if let Some(data) = super::super::lighting::baked_data::<ProbeVolumeData>(
                        &self.app.world,
                        entity,
                        ProbeVolumeData::baked_path,
                    )
                    .filter(|data| data.counts() == counts)
                    {
                        let total = data.probe_count();
                        let stride = total.div_ceil(512).max(1);
                        for index in (0..total).step_by(stride) {
                            let Some(sample) = data.sample(index) else {
                                continue;
                            };
                            let x = index as u32 % counts[0];
                            let y = index as u32 / counts[0] % counts[1];
                            let z = index as u32 / (counts[0] * counts[1]);
                            let local = -half
                                + volume.size
                                    * Vec3::new(
                                        x as f32 / (counts[0] - 1) as f32,
                                        y as f32 / (counts[1] - 1) as f32,
                                        z as f32 / (counts[2] - 1) as f32,
                                    );
                            let center = transform.position + transform.rotation * local;
                            let color = if sample.validity > 0.0 {
                                [80, 220, 120, 255]
                            } else {
                                [245, 80, 80, 255]
                            };
                            let radius = (volume.spacing * 0.08).min(0.12);
                            for axis in Vec3::AXES {
                                self.draw_world_segment(
                                    marks,
                                    center - axis * radius,
                                    center + axis * radius,
                                    view,
                                    color,
                                );
                            }
                        }
                    }
                },
            );
        self.draw_texel_density(marks, view);
    }

    fn draw_texel_density(&self, marks: &mut OverlayMarks, view: Mat4) {
        let Some(settings) = self
            .app
            .world
            .get_resource::<super::super::lighting::LightingGuideView>()
            .filter(|settings| settings.density)
        else {
            return;
        };
        let Some(entity) = self.selected_entity() else {
            return;
        };
        let Some(renderer) = self.app.world.get_component::<MeshRenderer3D>(entity) else {
            return;
        };
        let Some(filter) = self.app.world.get_component::<MeshFilter3D>(entity) else {
            return;
        };
        let Some(mesh) = filter.mesh.get() else {
            return;
        };
        let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let matrix = glam::Affine3A::from_scale_rotation_translation(
            transform.scale,
            transform.rotation,
            transform.position,
        );
        let Ok(density) = acacia_lightbake::lightmap_density(
            &mesh,
            matrix,
            settings.profile.lightmap_texels_per_unit as f32 * renderer.lightmap_scale,
            settings.profile.lightmap_max_size,
        ) else {
            return;
        };
        let ratio = density.actual_texels_per_unit / density.requested_texels_per_unit;
        let color = if ratio < 0.9 {
            [245, 90, 70, 255]
        } else if ratio > 1.1 {
            [80, 150, 255, 255]
        } else {
            [80, 225, 120, 255]
        };
        let indices = if mesh.indices.is_empty() {
            (0..mesh.positions.len() as u32).collect()
        } else {
            mesh.indices.clone()
        };
        let triangles = indices.as_chunks::<3>().0;
        let stride = triangles.len().div_ceil(4096).max(1);
        for triangle in triangles.iter().step_by(stride) {
            let points = triangle.map(|index| {
                matrix.transform_point3(Vec3::from_array(mesh.positions[index as usize]))
            });
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                self.draw_world_segment(marks, points[a], points[b], view, color);
            }
        }
    }
}
