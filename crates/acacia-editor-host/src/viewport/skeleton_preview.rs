use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_editor::state::{SkeletonPoseView, SkeletonPreviewMode};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, cube_mesh};
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Mat4, Quat, Vec3};

use super::ViewportRenderer;
use crate::viewport_contract::ViewportViewMode;

const COLORS: [[f32; 4]; 6] = [
    [0.18, 0.55, 0.95, 1.0],
    [0.95, 0.40, 0.16, 1.0],
    [1.0, 0.85, 0.18, 1.0],
    [0.95, 0.15, 0.12, 1.0],
    [0.25, 0.85, 0.20, 1.0],
    [0.15, 0.40, 1.0, 1.0],
];

struct Marker {
    transform: GlobalTransform3D,
    color: usize,
}

impl ViewportRenderer {
    /// Add read-only pose markers to an isolated asset preview. The caller clears
    /// the previous preview through `reload_world`; all markers join that same
    /// lifetime and are rendered by the normal GPU mesh path.
    pub fn show_skeleton_pose(
        &mut self,
        pose: &SkeletonPoseView,
        mode: SkeletonPreviewMode,
        selected: Option<usize>,
        frame: bool,
    ) {
        let mesh = Handle::<Mesh>::new(AssetId::new());
        mesh.set_loading();
        mesh.set_loaded(cube_mesh());
        let materials: [MaterialId; 6] = std::array::from_fn(|index| {
            MaterialId(AssetId::from_stable_name(&format!(
                "acacia://editor/skeleton-preview/color/{index}"
            )))
        });
        if let Some(store) = self.app.world.get_resource_mut::<MaterialStore>() {
            for (material, color) in materials.iter().zip(COLORS) {
                store.insert(
                    *material,
                    UnlitMaterial {
                        base_color: color,
                        ..Default::default()
                    },
                );
            }
        }
        for marker in pose_markers(pose, mode, selected) {
            let entity = self.app.world.spawn();
            self.app.world.add_component(
                entity,
                MeshFilter3D {
                    mesh: mesh.clone(),
                    lod_meshes: Vec::new(),
                },
            );
            self.app.world.add_component(
                entity,
                MeshRenderer3D {
                    material: materials[marker.color],
                    casts_shadows: false,
                    ..Default::default()
                },
            );
            self.app.world.add_component(entity, marker.transform);
            self.world_entities.push(entity);
        }
        self.set_selection(None);
        self.set_view_mode(ViewportViewMode::D3);
        if frame {
            let min = Vec3::from_array(pose.bounds_min);
            let max = Vec3::from_array(pose.bounds_max);
            self.editor_camera
                .frame((min + max) * 0.5, ((max - min).length() * 0.6).max(0.1));
        }
    }
}

fn pose_markers(
    pose: &SkeletonPoseView,
    mode: SkeletonPreviewMode,
    selected: Option<usize>,
) -> Vec<Marker> {
    let radius = (Vec3::from_array(pose.bounds_max) - Vec3::from_array(pose.bounds_min)).length();
    let thickness = (radius * 0.006).max(0.001);
    let mut markers = Vec::new();
    for (bind, color) in [(false, 0), (true, 1)] {
        if bind && mode == SkeletonPreviewMode::Rest || !bind && mode == SkeletonPreviewMode::Bind {
            continue;
        }
        for bone in &pose.bones {
            let matrix = Mat4::from_cols_array(if bind {
                &bone.bind_model
            } else {
                &bone.rest_model
            });
            let position = matrix.w_axis.truncate();
            let highlighted = selected == Some(bone.index);
            let color = if highlighted { 2 } else { color };
            markers.push(Marker {
                transform: GlobalTransform3D {
                    position,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::splat(thickness * if highlighted { 3.0 } else { 2.0 }),
                },
                color,
            });
            if let Some(parent) = bone.parent.and_then(|index| pose.bones.get(index)) {
                let matrix = Mat4::from_cols_array(if bind {
                    &parent.bind_model
                } else {
                    &parent.rest_model
                });
                if let Some(marker) = link(matrix.w_axis.truncate(), position, thickness, color) {
                    markers.push(marker);
                }
            }
            if highlighted {
                for (index, axis) in [matrix.x_axis, matrix.y_axis, matrix.z_axis]
                    .into_iter()
                    .enumerate()
                {
                    let end = position + axis.truncate().normalize_or_zero() * thickness * 12.0;
                    if let Some(marker) = link(position, end, thickness, 3 + index) {
                        markers.push(marker);
                    }
                }
            }
        }
    }
    markers
}

fn link(start: Vec3, end: Vec3, thickness: f32, color: usize) -> Option<Marker> {
    let delta = end - start;
    let length = delta.length();
    if !length.is_finite() || length <= f32::EPSILON {
        return None;
    }
    Some(Marker {
        transform: GlobalTransform3D {
            position: (start + end) * 0.5,
            rotation: Quat::from_rotation_arc(Vec3::Y, delta / length),
            scale: Vec3::new(thickness, length, thickness),
        },
        color,
    })
}

#[cfg(test)]
#[path = "../tests/viewport/skeleton_preview.rs"]
mod tests;
