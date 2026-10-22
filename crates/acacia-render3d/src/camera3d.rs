use std::collections::HashMap;

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_core::Entity;
use acacia_ecs::{Active, Component, GlobalTransform3D, Resource, World};
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};
use glam::camera::rh::proj::directx::{orthographic, perspective};
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec3, Vec4};

use crate::camera_selection3d::ExclusiveCamera3D;

use acacia_render::camera::{
    CameraClearMode, CameraRenderType, CameraViewport, CurrentRenderView, RenderViewSpace,
    Renderer3DId,
};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type")]
pub enum Projection {
    Perspective {
        fov_y: f32,
        aspect: f32,
        near: f32,
        far: f32,
    },
    Orthographic {
        left: f32,
        right: f32,
        bottom: f32,
        top: f32,
        near: f32,
        far: f32,
    },
}

/// Bright outdoor daylight exposure, chosen to correctly render the default
/// 100,000 lux directional light. Node files written before exposure existed
/// also decode to this value when they have no `ExposureEv100` key.
const DEFAULT_EV100: f32 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ExposureSettings {
    /// Photometric exposure value at ISO 100. A value of 15.0 suits full
    /// daylight, while roughly 3 suits a lit interior; this approximately
    /// 12-stop gap is why exposure is authored per camera.
    pub ev100: f32,
    /// Artistic exposure compensation, in stops.
    pub compensation: f32,
}

impl ExposureSettings {
    pub fn ev100_from_aperture_shutter_iso(aperture: f32, shutter_time: f32, iso: f32) -> f32 {
        (aperture * aperture / shutter_time * 100.0 / iso).log2()
    }

    pub fn exposure_multiplier(&self) -> f32 {
        2.0_f32.powf(self.compensation) / (1.2 * 2.0_f32.powf(self.ev100))
    }
}

impl Default for ExposureSettings {
    fn default() -> Self {
        Self {
            ev100: DEFAULT_EV100,
            compensation: 0.0,
        }
    }
}

impl DescriptorFieldGroup for ExposureSettings {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![
            desc::field_descriptor!(
                format!("{field}Ev100"),
                format!("{_display} EV100"),
                desc::FieldType::F32,
            ),
            desc::field_descriptor!(
                format!("{field}Compensation"),
                format!("{_display} Compensation"),
                desc::FieldType::F32,
            ),
        ]
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        table.insert(format!("{field}Ev100"), value.ev100.encode_field());
        table.insert(
            format!("{field}Compensation"),
            value.compensation.encode_field(),
        );
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        Ok(Self {
            ev100: group_key(component, &format!("{field}Ev100"), table, DEFAULT_EV100)?,
            compensation: group_key(component, &format!("{field}Compensation"), table, 0.0)?,
        })
    }
}

/// The field order is the descriptor's field order, which is the order the
/// inspector lays a camera out: framing, exposure, then whether it draws and
/// when, then what it clears to, then where it draws and what it sees, then the
/// renderer it draws with.
#[derive(
    Debug, Clone, serde::Serialize, serde::Deserialize, Component, acacia_node::NodeComponent,
)]
#[node_component(
    key = "acacia.render3d.Camera3D",
    icon = acacia_node::EditorIcons::CAMERA,
    name = "Camera3D",
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct Camera3D {
    #[node_component(rename = "Projection", group = Projection)]
    pub projection: Projection,
    #[serde(default)]
    #[node_component(rename = "Exposure", group = ExposureSettings)]
    pub exposure: ExposureSettings,
    #[node_component(rename = "Priority")]
    pub priority: i32,
    #[node_component(rename = "ClearMode")]
    pub clear_mode: CameraClearMode,
    #[node_component(rename = "RenderType")]
    pub render_type: CameraRenderType,
    #[node_component(rename = "ClearColor", group = acacia_render::camera::ClearColorKeys)]
    pub clear_color: [f32; 4],
    #[node_component(rename = "Viewport", group = CameraViewport)]
    pub viewport: CameraViewport,
    #[node_component(rename = "CullingMask", default = u32::MAX, attribute = "RenderLayers")]
    pub culling_mask: u32,
    #[node_component(rename = "TargetTexture", group = acacia_render::render_texture_asset::RenderTextureAssetField)]
    pub target_texture: u64,
    #[node_component(rename = "Renderer")]
    pub renderer: Renderer3DId,
}

pub fn camera3d_viewports_into(world: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    let exclusive = ExclusiveCamera3D::of(world);
    world.query_each::<(Entity, &Camera3D), Active, ()>(|(entity, camera)| {
        if ExclusiveCamera3D::admits(exclusive.as_ref(), entity) {
            viewports.insert(entity, camera.viewport.sanitized());
        }
    });
}

impl acacia_render::render_texture_asset::RenderTextureCamera for Camera3D {
    fn target_texture(&self) -> u64 {
        self.target_texture
    }
    fn set_target_texture(&mut self, handle: u64) {
        self.target_texture = handle;
    }
}

pub fn is_camera3d_target(world: &World, target: Entity) -> bool {
    world.get_component::<Camera3D>(target).is_some()
}

#[derive(Debug, Default, Clone)]
pub struct CameraOverlayStack {
    overlays_by_base: HashMap<Entity, Vec<Entity>>,
}

impl Resource for CameraOverlayStack {}

impl CameraOverlayStack {
    pub fn overlays(&self, base: Entity) -> &[Entity] {
        self.overlays_by_base
            .get(&base)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn set_overlays(&mut self, base: Entity, overlays: Vec<Entity>) {
        let mut unique = Vec::with_capacity(overlays.len());
        for overlay in overlays {
            if overlay != base && !unique.contains(&overlay) {
                unique.push(overlay);
            }
        }

        if unique.is_empty() {
            self.overlays_by_base.remove(&base);
        } else {
            self.overlays_by_base.insert(base, unique);
        }
    }

    pub fn add_overlay(&mut self, base: Entity, overlay: Entity) {
        if overlay == base {
            return;
        }
        let overlays = self.overlays_by_base.entry(base).or_default();
        if !overlays.contains(&overlay) {
            overlays.push(overlay);
        }
    }

    pub fn remove_overlay(&mut self, base: Entity, overlay: Entity) {
        if let Some(overlays) = self.overlays_by_base.get_mut(&base) {
            overlays.retain(|entity| *entity != overlay);
            if overlays.is_empty() {
                self.overlays_by_base.remove(&base);
            }
        }
    }

    pub fn clear(&mut self, base: Entity) {
        self.overlays_by_base.remove(&base);
    }

    pub fn overlay_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.overlays_by_base
            .values()
            .flat_map(|overlays| overlays.iter().copied())
    }
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 16.0 / 9.0,
                near: 0.1,
                far: 1000.0,
            },
            exposure: ExposureSettings::default(),
            priority: 0,
            clear_mode: CameraClearMode::Skybox,
            render_type: CameraRenderType::Base,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            viewport: CameraViewport::FULL,
            culling_mask: u32::MAX,
            target_texture: 0,
            renderer: Renderer3DId::default(),
        }
    }
}

impl Camera3D {
    pub fn projection_matrix(&self) -> Mat4 {
        match self.projection {
            Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            } => perspective(fov_y, aspect, near, far),
            Projection::Orthographic {
                left,
                right,
                bottom,
                top,
                near,
                far,
            } => orthographic(left, right, bottom, top, near, far),
        }
    }

    pub fn view_matrix(&self, transform: &GlobalTransform3D) -> Mat4 {
        let forward = transform.rotation * Vec3::Z;
        let up = transform.rotation * Vec3::Y;
        look_at_mat4(transform.position, transform.position + forward, up)
    }

    pub fn frustum(&self, transform: &GlobalTransform3D) -> Frustum {
        Frustum::from_view_proj(self.projection_matrix() * self.view_matrix(transform))
    }

    pub fn near(&self) -> f32 {
        match self.projection {
            Projection::Perspective { near, .. } | Projection::Orthographic { near, .. } => near,
        }
    }

    pub fn far(&self) -> f32 {
        match self.projection {
            Projection::Perspective { far, .. } | Projection::Orthographic { far, .. } => far,
        }
    }
}

/// Build the neutral [`CurrentRenderView`] contract from an authored 3D camera.
///
/// `CurrentRenderView` is owned by the dimension-neutral render core, so the
/// 3D constructor is a free function here rather than an inherent method.
pub fn current_render_view_from_camera3d(
    entity: Entity,
    camera: &Camera3D,
    transform: &GlobalTransform3D,
) -> CurrentRenderView {
    CurrentRenderView {
        entity: Some(entity),
        space: RenderViewSpace::World3D,
        view_projection: camera.projection_matrix() * camera.view_matrix(transform),
        camera_rotation: transform.rotation,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
    }
}

#[derive(Debug, Clone)]
pub struct Frustum {
    pub planes: [Vec4; 6],
}

impl Frustum {
    pub fn from_view_proj(vp: Mat4) -> Self {
        let row0 = vp.row(0);
        let row1 = vp.row(1);
        let row2 = vp.row(2);
        let row3 = vp.row(3);
        let mut planes = [
            row3 + row0,
            row3 - row0,
            row3 + row1,
            row3 - row1,
            row3 + row2,
            row3 - row2,
        ];
        for plane in &mut planes {
            let len = Vec3::new(plane.x, plane.y, plane.z).length();
            if len > 0.0 {
                *plane /= len;
            }
        }
        Self { planes }
    }

    pub fn contains_sphere(&self, center: Vec3, radius: f32) -> bool {
        self.planes.iter().all(|plane| {
            plane.x * center.x + plane.y * center.y + plane.z * center.z + plane.w >= -radius
        })
    }
}

#[cfg(test)]
#[path = "tests/camera3d/exposure_tests/mod.rs"]
mod exposure_tests;

#[cfg(test)]
#[path = "tests/camera3d/mod.rs"]
mod tests;
