use super::*;
use acacia_light3d::{ProbeVolume, ProbeVolumeData, ReflectionProbe, ReflectionProbeInfluence};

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
                    if let Some(data) = self
                        .baked_data::<ProbeVolumeData>(entity, ProbeVolumeData::baked_path)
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
    }
}
