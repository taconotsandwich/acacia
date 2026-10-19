//! `SpriteViewBuffer` — GPU uniform buffer + bind group holding the active
//! `Camera2D`'s orthographic view-projection matrix, or a 3D camera's view, and
//! the scale into the scene-referred light of the output being rendered.
//!
//! Built lazily once `SpriteRenderResources` is ready (the bind group layout
//! comes from there). Updated each frame by
//! `prepare_sprite_view_uniform_system` so the matrix tracks the active
//! camera's world position + zoom + screen size.

use acacia_core::Resource;
use acacia_ecs::world::World;
use acacia_gpu::GpuDevice;
use acacia_render::{CurrentRenderView, RenderViewSpace};
use glam::camera::rh::proj::directx::orthographic;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::camera2d::{
    camera2d_target_size, Camera2D, PixelsPerUnit, ScreenSize, DEFAULT_FAR, DEFAULT_NEAR,
};
use crate::camera_selection::{active_render_camera2d, RenderCamera2D};
use crate::pipeline::ViewUniform;
use crate::render_resources::SpriteRenderResources;

/// GPU uniform buffer + bind group for the active 2D camera's view-projection.
///
/// The buffer is created once (the bind group with it); the contents are
/// rewritten each frame via `queue.write_buffer`. Survives across camera
/// changes — only the matrix data needs updating — but not across a
/// `SpriteRenderResources` rebuild, which replaces the bind group layout.
pub struct SpriteViewBuffer {
    pub buffer: acacia_gpu::api::Buffer,
    pub bind_group: acacia_gpu::api::BindGroup,
    /// The layout `bind_group` was created from. `SpriteRenderResources` is
    /// rebuilt whenever the sprite target format changes -- a project whose
    /// authored renderer draws into the graph output changes format once that
    /// pipeline is built -- and a bind group only works with the layout it was
    /// created from, so this buffer is rebuilt along with it.
    layout: acacia_gpu::api::BindGroupLayout,
}

impl Resource for SpriteViewBuffer {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for SpriteViewBuffer {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for SpriteViewBuffer {}

impl SpriteViewBuffer {
    fn new(
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<Self, acacia_gpu::GpuError> {
        let buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
            label: Some("acacia.render2d.view_uniform"),
            size: std::mem::size_of::<ViewUniform>() as u64,
            usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
        })?;
        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.render2d.view_bg"),
            layout,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })?;
        Ok(Self {
            buffer,
            bind_group,
            layout: layout.clone(),
        })
    }
}

#[derive(Default)]
struct SpriteViewUniformState {
    last_key: Option<[u32; 20]>,
}

impl Resource for SpriteViewUniformState {}

/// Compute the orthographic view-projection matrix for a 2D camera at
/// `cam_pos` with the given zoom / screen / PPU. The shader receives it as
/// a WGSL `mat4x4<f32>` (column-major), produced via `to_cols_array_2d`.
///
/// glam's `rh::proj::directx::orthographic` already targets wgpu's `[0, 1]` depth range, so
/// world `z = 0` lands at NDC `z = 0.5` (mid-range, valid). The sprite
/// shader doesn't depth-test, so the exact mapping doesn't matter, but the
/// math is consistent with the rest of the engine.
pub fn build_view_projection(
    cam2d: &Camera2D,
    cam_pos: Vec2,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> Mat4 {
    // Match the existing 3D side's `orthographic` convention so depth
    // handedness stays consistent across the engine — the sprite shader
    // doesn't depth-test anyway, but consistency means a future depth-aware
    // 2D feature wouldn't have to invert anything.
    let (half_w, half_h) = crate::camera2d::ortho_half_extents(cam2d, screen, ppu);

    let proj = orthographic(-half_w, half_w, -half_h, half_h, DEFAULT_NEAR, DEFAULT_FAR);
    let view = Mat4::from_translation(Vec3::new(-cam_pos.x, -cam_pos.y, 0.0));
    proj * view
}

fn view_uniform_key(uniform: &ViewUniform) -> [u32; 20] {
    bytemuck::cast(*uniform)
}

pub(crate) fn sprite_view_data(
    camera: &RenderCamera2D,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> (CurrentRenderView, ViewUniform) {
    let view_projection =
        build_view_projection(&camera.camera, camera.transform.position, screen, ppu);
    (
        CurrentRenderView {
            entity: Some(camera.entity),
            space: RenderViewSpace::World2D,
            view_projection,
            camera_rotation: Quat::IDENTITY,
            target_texture: (camera.camera.target_texture != 0)
                .then_some(camera.camera.target_texture),
        },
        ViewUniform::new(view_projection.to_cols_array_2d(), 1.0),
    )
}

/// Whether the cached view bind group is missing, or was created from a bind
/// group layout that `SpriteRenderResources` has since replaced.
fn sprite_view_buffer_is_stale(world: &World) -> bool {
    let Some(buffer) = world.get_resource::<SpriteViewBuffer>() else {
        return true;
    };
    world
        .get_resource::<SpriteRenderResources>()
        .is_some_and(|resources| buffer.layout != resources.view_bgl)
}

/// `PreRender` system: pick the active `Camera2D` (highest priority, then lower entity index), compute
/// its world-space VP matrix, and write the result to `SpriteViewBuffer.buffer`.
/// Creates `SpriteViewBuffer` lazily on first run once `SpriteRenderResources`
/// is available.
///
/// Runs after `prepare_sprite_render_resources_system` (registered first by
/// the plugin, so exclusive-system insertion order ensures it executes
/// first).
pub fn prepare_sprite_view_uniform_system(world: &mut World) {
    let camera = active_render_camera2d(world);
    prepare_sprite_view_uniform(world, camera.as_ref(), 1.0);
}

/// Write `camera`'s view-projection and the `color_scale` into the light of
/// the output it draws in into `SpriteViewBuffer`, so the draws that follow
/// render from it.
pub(crate) fn prepare_sprite_view_uniform(
    world: &mut World,
    camera: Option<&RenderCamera2D>,
    color_scale: f32,
) {
    let Some(created_buffer) = ensure_sprite_view_buffer(world) else {
        return;
    };

    // Phase 2: build the camera's shared view data.
    let Some((current_view, uniform)) =
        camera.map(|camera| camera2d_view_data(world, camera, color_scale))
    else {
        // No camera. On the very first frame, `SpriteViewBuffer.buffer` has
        // never received an initial upload and reads as all-zeros. Later frames
        // keep whatever VP the last camera frame produced. The render feature
        // independently skips drawing without an active camera, so a stale
        // / zero matrix never hits a draw.
        world.remove_resource::<CurrentRenderView>();
        return;
    };

    // Phase 3: compute VP and upload via the queue.
    world.insert_resource(current_view);
    upload_sprite_view_uniform(world, &uniform, created_buffer);
}

/// Write the `color_scale` into the light of the output being rendered into
/// the uniform of `camera`, whose view and draws are already prepared.
pub(crate) fn rescale_sprite_view_uniform(
    world: &mut World,
    camera: &RenderCamera2D,
    color_scale: f32,
) {
    let Some(created_buffer) = ensure_sprite_view_buffer(world) else {
        return;
    };
    let (_, uniform) = camera2d_view_data(world, camera, color_scale);
    upload_sprite_view_uniform(world, &uniform, created_buffer);
}

/// `camera`'s view in its target, and its uniform with `color_scale`.
fn camera2d_view_data(
    world: &World,
    camera: &RenderCamera2D,
    color_scale: f32,
) -> (CurrentRenderView, ViewUniform) {
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let size = camera2d_target_size(world, &camera.camera);
    let (view, uniform) = sprite_view_data(camera, &size, &ppu);
    (
        view,
        ViewUniform {
            color_scale,
            ..uniform
        },
    )
}

/// Write a 3D camera's `view_projection` and the `color_scale` into its
/// scene-referred light into `SpriteViewBuffer`, so the draws that follow
/// render the sprites in its world.
pub(crate) fn prepare_world_sprite_view_uniform(
    world: &mut World,
    view_projection: Mat4,
    color_scale: f32,
) {
    let Some(created_buffer) = ensure_sprite_view_buffer(world) else {
        return;
    };
    let uniform = ViewUniform::new(view_projection.to_cols_array_2d(), color_scale);
    upload_sprite_view_uniform(world, &uniform, created_buffer);
}

/// Create `SpriteViewBuffer` if it is missing or stale, once the GPU and the
/// sprite pipeline resources are present. Returns whether it was created, or
/// `None` when it cannot be yet.
fn ensure_sprite_view_buffer(world: &mut World) -> Option<bool> {
    if !sprite_view_buffer_is_stale(world) {
        return Some(false);
    }
    let gpu = world.get_resource::<GpuDevice>()?;
    let resources = world.get_resource::<SpriteRenderResources>()?;
    let Ok(buffer) = SpriteViewBuffer::new(&gpu, &resources.view_bgl) else {
        tracing::error!("failed to initialize sprite view buffer");
        return None;
    };
    drop(resources);
    drop(gpu);
    world.insert_resource(buffer);
    Some(true)
}

/// Upload `uniform` into `SpriteViewBuffer` unless it already holds it.
fn upload_sprite_view_uniform(world: &mut World, uniform: &ViewUniform, created_buffer: bool) {
    let uniform_key = view_uniform_key(uniform);
    let mut upload_state = world
        .remove_resource::<SpriteViewUniformState>()
        .unwrap_or_default();
    if !created_buffer && upload_state.last_key == Some(uniform_key) {
        world.insert_resource(upload_state);
        return;
    }

    let upload_result = {
        let gpu = world.get_resource::<GpuDevice>();
        let buffer_res = world.get_resource::<SpriteViewBuffer>();
        match (gpu.as_deref(), buffer_res.as_deref()) {
            (Some(gpu), Some(buffer_res)) => {
                Some(gpu.write_buffer(&buffer_res.buffer, 0, bytemuck::bytes_of(uniform)))
            }
            _ => None,
        }
    };
    let Some(upload_result) = upload_result else {
        world.insert_resource(upload_state);
        return;
    };
    if let Err(error) = upload_result {
        tracing::warn!(%error, "failed to upload sprite view uniform");
        world.insert_resource(upload_state);
        return;
    }
    upload_state.last_key = Some(uniform_key);
    world.insert_resource(upload_state);
}

/// Helper to register the prepare system. Called from `RenderPlugin2D`.
/// Must be registered *after* `register_lazy_init_system` so the resource
/// dependency order is right.
pub(crate) fn register_view_uniform_system(app: &mut acacia_app::App) {
    app.add_exclusive_system(
        acacia_ecs::Phase::PreRender,
        prepare_sprite_view_uniform_system,
    );
}

#[cfg(test)]
#[path = "tests/view_uniform/mod.rs"]
mod tests;
