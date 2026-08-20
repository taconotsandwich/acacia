//! `SpriteViewBuffer` — GPU uniform buffer + bind group holding the active
//! `Camera2D`'s orthographic view-projection matrix.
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

use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize, DEFAULT_FAR, DEFAULT_NEAR};
use crate::camera_selection::active_camera2d_with_transform;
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
    last_key: Option<[[u32; 4]; 4]>,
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
    let zoom = cam2d.zoom.abs().max(f32::EPSILON);
    let ppu_v = ppu.0.abs().max(f32::EPSILON);
    let h_pixels = screen.height.max(1) as f32;
    let w_pixels = screen.width.max(1) as f32;
    let half_h = h_pixels / (2.0 * ppu_v * zoom);
    let aspect = w_pixels / h_pixels;
    let half_w = half_h * aspect;

    let proj = orthographic(-half_w, half_w, -half_h, half_h, DEFAULT_NEAR, DEFAULT_FAR);
    let view = Mat4::from_translation(Vec3::new(-cam_pos.x, -cam_pos.y, 0.0));
    proj * view
}

fn view_uniform_key(uniform: &ViewUniform) -> [[u32; 4]; 4] {
    uniform.view_projection.map(|col| col.map(f32::to_bits))
}

pub(crate) fn active_sprite_view_data(
    world: &World,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> Option<(CurrentRenderView, ViewUniform)> {
    let (entity, camera, transform) = active_camera2d_with_transform(world)?;
    let view_projection = build_view_projection(&camera, transform.position, screen, ppu);
    Some((
        CurrentRenderView {
            entity: Some(entity),
            space: RenderViewSpace::World2D,
            view_projection,
            camera_rotation: Quat::IDENTITY,
            target_texture: None,
        },
        ViewUniform {
            view_projection: view_projection.to_cols_array_2d(),
        },
    ))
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

/// `EarlyUpdate` system: pick the active `Camera2D` (highest priority, then lower entity index), compute
/// its world-space VP matrix, and write the result to `SpriteViewBuffer.buffer`.
/// Creates `SpriteViewBuffer` lazily on first run once `SpriteRenderResources`
/// is available.
///
/// Runs after `prepare_sprite_render_resources_system` (registered first by
/// the plugin, so exclusive-system insertion order ensures it executes
/// first).
pub fn prepare_sprite_view_uniform_system(world: &mut World) {
    // Phase 1: lazy buffer + bind group creation, gated on GpuDevice + the
    // sprite pipeline resource being present.
    let mut created_buffer = false;
    if sprite_view_buffer_is_stale(world) {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(resources) = world.get_resource::<SpriteRenderResources>() else {
            return;
        };
        let Ok(buffer) = SpriteViewBuffer::new(&gpu, &resources.view_bgl) else {
            tracing::error!("failed to initialize sprite view buffer");
            return;
        };
        drop(resources);
        drop(gpu);
        world.insert_resource(buffer);
        created_buffer = true;
    }

    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();

    // Phase 2: pick the active 2D camera and build the shared view data.
    let Some((current_view, uniform)) = active_sprite_view_data(world, &screen, &ppu) else {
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
    let uniform_key = view_uniform_key(&uniform);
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
                Some(gpu.write_buffer(&buffer_res.buffer, 0, bytemuck::bytes_of(&uniform)))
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
        acacia_ecs::Phase::EarlyUpdate,
        prepare_sprite_view_uniform_system,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_camera() -> Camera2D {
        Camera2D::default()
    }

    #[test]
    fn vp_at_default_centers_origin() {
        // Identity camera (zoom=1, ppu=100, 800x600 screen, position (0, 0))
        // should produce a VP that maps world (0, 0) to clip (0, 0, ...).
        let cam = make_camera();
        let screen = ScreenSize {
            width: 800,
            height: 600,
        };
        let ppu = PixelsPerUnit(100.0);
        let vp = build_view_projection(&cam, Vec2::ZERO, &screen, &ppu);

        let world_origin = glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
        let clip = vp * world_origin;
        assert!(clip.x.abs() < 1e-5);
        assert!(clip.y.abs() < 1e-5);
    }

    #[test]
    fn vp_translates_with_camera_position() {
        // A camera at world (5, 0) should map world (5, 0) to clip (0, 0).
        let cam = make_camera();
        let screen = ScreenSize {
            width: 800,
            height: 600,
        };
        let ppu = PixelsPerUnit(100.0);
        let vp = build_view_projection(&cam, Vec2::new(5.0, 0.0), &screen, &ppu);

        let world_pt = glam::Vec4::new(5.0, 0.0, 0.0, 1.0);
        let clip = vp * world_pt;
        assert!(clip.x.abs() < 1e-5);
        assert!(clip.y.abs() < 1e-5);
    }

    #[test]
    fn vp_at_default_maps_viewport_edges_to_unit_clip() {
        // With default ortho (half_h = h_pixels / (2*ppu*zoom)) at 800x600,
        // ppu=100, zoom=1: half_h = 3.0, half_w = 4.0 (aspect 4:3).
        // World (4, 0) should map to clip x = +1.
        let cam = make_camera();
        let screen = ScreenSize {
            width: 800,
            height: 600,
        };
        let ppu = PixelsPerUnit(100.0);
        let vp = build_view_projection(&cam, Vec2::ZERO, &screen, &ppu);

        let world_right_edge = glam::Vec4::new(4.0, 0.0, 0.0, 1.0);
        let clip = vp * world_right_edge;
        assert!(
            (clip.x - 1.0).abs() < 1e-4,
            "expected clip.x ≈ 1.0, got {}",
            clip.x
        );
    }

    #[test]
    fn system_no_op_without_gpu_or_resources() {
        // Headless build: no GpuDevice, no SpriteRenderResources. The system
        // must silently no-op (no panic, no resource insertion). Same
        // contract as `prepare_sprite_render_resources_system`.
        let mut world = acacia_ecs::world::World::new();
        prepare_sprite_view_uniform_system(&mut world);
        assert!(world.get_resource::<SpriteViewBuffer>().is_none());
    }

    #[test]
    fn vp_zoom_scales_viewport() {
        // Zoom = 2 halves the visible world area; world (2, 0) should map to
        // clip x = +1 (instead of x = +4 at zoom 1).
        let cam = Camera2D {
            zoom: 2.0,
            ..Default::default()
        };
        let screen = ScreenSize {
            width: 800,
            height: 600,
        };
        let ppu = PixelsPerUnit(100.0);
        let vp = build_view_projection(&cam, Vec2::ZERO, &screen, &ppu);

        let world_right_edge = glam::Vec4::new(2.0, 0.0, 0.0, 1.0);
        let clip = vp * world_right_edge;
        assert!(
            (clip.x - 1.0).abs() < 1e-4,
            "expected clip.x ≈ 1.0 at zoom 2, got {}",
            clip.x
        );
    }

    #[test]
    fn view_uniform_key_tracks_matrix_changes() {
        let cam = make_camera();
        let screen = ScreenSize {
            width: 800,
            height: 600,
        };
        let ppu = PixelsPerUnit(100.0);
        let first = ViewUniform {
            view_projection: build_view_projection(&cam, Vec2::ZERO, &screen, &ppu)
                .to_cols_array_2d(),
        };
        let same = ViewUniform {
            view_projection: build_view_projection(&cam, Vec2::ZERO, &screen, &ppu)
                .to_cols_array_2d(),
        };
        let moved = ViewUniform {
            view_projection: build_view_projection(&cam, Vec2::new(1.0, 0.0), &screen, &ppu)
                .to_cols_array_2d(),
        };

        assert_eq!(view_uniform_key(&first), view_uniform_key(&same));
        assert_ne!(view_uniform_key(&first), view_uniform_key(&moved));
    }
}
