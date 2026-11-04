use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_editor::clip_preview::{ClipPosePreview, ClipPreviewSnapshot};
use acacia_editor::pose_preview::PosePreviewFrame;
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
        self.show_pose_markers(
            pose_markers(pose, mode, selected),
            pose.bounds_min,
            pose.bounds_max,
            frame,
        );
    }

    pub fn show_retarget_pose(
        &mut self,
        pose: &acacia_editor::retarget_authoring::RetargetPosePreview,
        frame: bool,
    ) {
        let thickness = ((Vec3::from_array(pose.bounds_max) - Vec3::from_array(pose.bounds_min))
            .length()
            * 0.006)
            .max(0.001);
        let mut markers = Vec::new();
        for (pose, color) in [(&pose.source, 0), (&pose.target, 1)] {
            let bones: Vec<_> = pose
                .parents
                .iter()
                .copied()
                .zip(pose.model_matrices.iter().map(Mat4::from_cols_array))
                .collect();
            append_pose_markers(&mut markers, &bones, |_| color, None, thickness);
        }
        self.show_pose_markers(markers, pose.bounds_min, pose.bounds_max, frame);
    }

    /// The solved pose, with the bones the node names and the targets a drag can
    /// move standing out from it.
    #[cfg(feature = "editor-package-acacia-graph")]
    pub fn show_ik_pose(&mut self, pose: &acacia_editor::ik_authoring::IkPosePreview, frame: bool) {
        self.show_pose_markers(
            ik_pose_markers(pose),
            pose.bounds_min,
            pose.bounds_max,
            frame,
        );
    }

    /// The sampled pose in place, with the path the clip's root motion takes
    /// and where along it this frame is.
    pub fn show_clip_pose(
        &mut self,
        preview: &ClipPreviewSnapshot,
        pose: &ClipPosePreview,
        selected: Option<usize>,
        frame: bool,
    ) {
        self.show_pose_markers(
            clip_pose_markers(preview, pose, selected),
            preview.facts.bounds_min,
            preview.facts.bounds_max,
            frame,
        );
    }

    /// Show one evaluated pose, the way a retarget preview shows its source.
    pub fn show_pose_frame(&mut self, pose: &PosePreviewFrame, frame: bool) {
        let markers = weighted_markers(pose, &|_| 0, None);
        self.show_pose_markers(markers, pose.bounds_min, pose.bounds_max, frame);
    }

    /// Show one pose with each bone coloured by what a mask lets through to it.
    pub fn show_bone_weights(
        &mut self,
        pose: &PosePreviewFrame,
        weights: &[f64],
        selected: Option<usize>,
        frame: bool,
    ) {
        let color = |bone: usize| weights.get(bone).map_or(0, |weight| weight_color(*weight));
        let markers = weighted_markers(pose, &color, selected);
        self.show_pose_markers(markers, pose.bounds_min, pose.bounds_max, frame);
    }

    fn show_pose_markers(
        &mut self,
        markers: Vec<Marker>,
        bounds_min: [f32; 3],
        bounds_max: [f32; 3],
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
        for marker in markers {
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
            let min = Vec3::from_array(bounds_min);
            let max = Vec3::from_array(bounds_max);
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
        let bones: Vec<_> = pose
            .bones
            .iter()
            .map(|bone| {
                (
                    bone.parent,
                    Mat4::from_cols_array(if bind {
                        &bone.bind_model
                    } else {
                        &bone.rest_model
                    }),
                )
            })
            .collect();
        append_pose_markers(&mut markers, &bones, |_| color, selected, thickness);
    }
    markers
}

/// Blue where a mask keeps the layer out, green where it lets it through whole,
/// orange in between.
fn weight_color(weight: f64) -> usize {
    if weight <= 0.0 {
        0
    } else if weight >= 1.0 {
        4
    } else {
        1
    }
}

fn weighted_markers(
    pose: &PosePreviewFrame,
    color: &dyn Fn(usize) -> usize,
    selected: Option<usize>,
) -> Vec<Marker> {
    let thickness =
        ((Vec3::from_array(pose.bounds_max) - Vec3::from_array(pose.bounds_min)).length() * 0.006)
            .max(0.001);
    let bones: Vec<_> = pose
        .parents
        .iter()
        .copied()
        .zip(pose.model_matrices.iter().map(Mat4::from_cols_array))
        .collect();
    let mut markers = Vec::new();
    append_pose_markers(&mut markers, &bones, color, selected, thickness);
    markers
}

fn clip_pose_markers(
    preview: &ClipPreviewSnapshot,
    pose: &ClipPosePreview,
    selected: Option<usize>,
) -> Vec<Marker> {
    let facts = &preview.facts;
    let radius = (Vec3::from_array(facts.bounds_max) - Vec3::from_array(facts.bounds_min)).length();
    let thickness = (radius * 0.006).max(0.001);
    let bones: Vec<_> = pose
        .parents
        .iter()
        .copied()
        .zip(
            pose.bones
                .iter()
                .map(|bone| Mat4::from_cols_array(&bone.model)),
        )
        .collect();
    let mut markers = Vec::new();
    append_pose_markers(&mut markers, &bones, |_| 0, selected, thickness);
    for step in facts.root_motion_trail.windows(2) {
        let (start, end) = (Vec3::from_array(step[0]), Vec3::from_array(step[1]));
        markers.extend(link(start, end, thickness, 1));
    }
    if let Some(root) = &preview.frame.root_motion {
        markers.push(Marker {
            transform: GlobalTransform3D {
                position: Vec3::from_array(root.translation),
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(thickness * 3.0),
            },
            color: 1,
        });
    }
    markers
}

#[cfg(feature = "editor-package-acacia-graph")]
fn ik_pose_markers(pose: &acacia_editor::ik_authoring::IkPosePreview) -> Vec<Marker> {
    let radius = (Vec3::from_array(pose.bounds_max) - Vec3::from_array(pose.bounds_min)).length();
    let thickness = (radius * 0.006).max(0.001);
    let bones: Vec<_> = pose
        .frame
        .parents
        .iter()
        .copied()
        .zip(pose.frame.model_matrices.iter().map(Mat4::from_cols_array))
        .collect();
    let mut markers = Vec::new();
    append_pose_markers(&mut markers, &bones, |_| 0, None, thickness);
    let cube = |position: Vec3, size: f32, color: usize| Marker {
        transform: GlobalTransform3D {
            position,
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(thickness * size),
        },
        color,
    };
    for (_, matrix) in pose.bones.iter().filter_map(|bone| bones.get(*bone)) {
        markers.push(cube(matrix.w_axis.truncate(), 3.0, 2));
    }
    for handle in &pose.handles {
        markers.push(cube(Vec3::from_array(handle.position), 5.0, 1));
    }
    markers
}

fn append_pose_markers(
    markers: &mut Vec<Marker>,
    bones: &[(Option<usize>, Mat4)],
    color: impl Fn(usize) -> usize,
    selected: Option<usize>,
    thickness: f32,
) {
    for (index, (parent, matrix)) in bones.iter().enumerate() {
        let position = matrix.w_axis.truncate();
        let highlighted = selected == Some(index);
        let color = if highlighted { 2 } else { color(index) };
        markers.push(Marker {
            transform: GlobalTransform3D {
                position,
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(thickness * if highlighted { 3.0 } else { 2.0 }),
            },
            color,
        });
        if let Some((_, matrix)) = parent.and_then(|index| bones.get(index))
            && let Some(marker) = link(matrix.w_axis.truncate(), position, thickness, color)
        {
            markers.push(marker);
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
