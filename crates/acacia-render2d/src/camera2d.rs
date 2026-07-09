//! `Camera2D` component + the system that syncs its data to the 3D `Camera3D`
//! component for the renderer to consume.
//!
//! The 2D camera is a convenience wrapper over `acacia_render::Camera3D`:
//! attaching `Camera2D` to an entity (alongside `Camera3D`) causes
//! `sync_camera2d_projection_system` to override the entity's `Camera3D.projection`
//! to an orthographic projection derived from the active screen size, the
//! project-wide `PixelsPerUnit`, and the `Camera2D.zoom`. Active-camera
//! selection (highest `priority` wins) is delegated to the existing 3D camera
//! infrastructure via the same `priority: i32` field.

use acacia_core::{Entity, Resource};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::{Component, World};
use acacia_render::camera::{Camera3D, CameraClearMode, CameraRenderType, Projection};
pub use acacia_render::ScreenSize;
use acacia_render::{CameraRenderSource, CameraSourceKind};
use glam::Vec2;

use crate::rect2::Rect2;

/// Default ortho near plane (matches pinned 2D convention).
pub const DEFAULT_NEAR: f32 = -1000.0;
/// Default ortho far plane (matches pinned 2D convention).
pub const DEFAULT_FAR: f32 = 1000.0;
/// Default zoom (matches pinned 2D convention).
pub const DEFAULT_ZOOM: f32 = 1.0;
/// Default `pixels_per_unit` (matches pinned 2D convention).
pub const DEFAULT_PIXELS_PER_UNIT: f32 = 100.0;

/// 2D camera marker + zoom + clear color.
///
/// Spec section "Conventions and Defaults":
/// - `zoom = 1.0`
/// - `background_color = [0, 0, 0, 1]` (opaque black)
/// - `priority = 0` (active camera selected by highest priority; ties broken
///   by entity index)
/// - `enabled = true`
///
/// `#[repr(C)]` is required because `acacia-scripting-core::ffi::camera_2d`
/// reinterprets pointers to this struct as `Camera2DLayout` for the FFI
/// get/set bridge. Without a stable layout, Rust would be free to reorder
/// fields and the cast would scramble RGBA channels.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct Camera2D {
    pub zoom: f32,
    pub background_color: [f32; 4],
    pub viewport: [f32; 4],
    pub target_texture: u64,
    pub culling_mask: u32,
    pub priority: i32,
    pub enabled: bool,
    pub clear_mode: u8,
}

// Layout contract for `acacia-scripting-core`'s `Camera2DLayout` mirror. Both
// crates rely on this exact ordering; if anyone reorders or adds a field
// here, the FFI cast in `ffi/camera_2d.rs` silently scrambles RGBA channels
// (we hit that bug already — the win-state recolor read garbage values).
// Keep this in sync with the mirror struct on the scripting side.
const _: () = {
    assert!(std::mem::size_of::<Camera2D>() == 64);
    assert!(std::mem::offset_of!(Camera2D, zoom) == 0);
    assert!(std::mem::offset_of!(Camera2D, background_color) == 4);
    assert!(std::mem::offset_of!(Camera2D, viewport) == 20);
    assert!(std::mem::offset_of!(Camera2D, target_texture) == 40);
    assert!(std::mem::offset_of!(Camera2D, culling_mask) == 48);
    assert!(std::mem::offset_of!(Camera2D, priority) == 52);
    assert!(std::mem::offset_of!(Camera2D, enabled) == 56);
    assert!(std::mem::offset_of!(Camera2D, clear_mode) == 57);
};

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            zoom: DEFAULT_ZOOM,
            background_color: [0.0, 0.0, 0.0, 1.0],
            viewport: [0.0, 0.0, 1.0, 1.0],
            target_texture: 0,
            culling_mask: u32::MAX,
            priority: 0,
            enabled: true,
            clear_mode: CameraClearMode::SolidColor as u8,
        }
    }
}

impl Camera2D {
    pub fn viewport(&self) -> acacia_render::CameraViewport {
        acacia_render::CameraViewport {
            x: self.viewport[0],
            y: self.viewport[1],
            width: self.viewport[2],
            height: self.viewport[3],
        }
    }

    pub fn clear_mode(&self) -> CameraClearMode {
        match self.clear_mode {
            0 => CameraClearMode::Skybox,
            1 => CameraClearMode::SolidColor,
            2 => CameraClearMode::DepthOnly,
            3 => CameraClearMode::DontClear,
            _ => CameraClearMode::SolidColor,
        }
    }
}

pub fn camera2d_sources_into(world: &World, sources: &mut Vec<CameraRenderSource>) {
    world.query_each::<(Entity, &Camera2D), ()>(|(entity, camera)| {
        sources.retain(|source| source.entity != entity);
        if !camera.enabled {
            return;
        }
        sources.push(CameraRenderSource {
            entity,
            kind: CameraSourceKind::Camera2D,
            priority: camera.priority,
            enabled: camera.enabled,
            render_type: CameraRenderType::Base,
            clear_mode: camera.clear_mode(),
            viewport: camera.viewport().sanitized(),
            culling_mask: camera.culling_mask,
            target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
        });
    });
}

/// Project-wide pixels-per-unit. Default `100.0` (matches Unity's convention
/// and the pinned 2D defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelsPerUnit(pub f32);

impl Default for PixelsPerUnit {
    fn default() -> Self {
        Self(DEFAULT_PIXELS_PER_UNIT)
    }
}

impl Resource for PixelsPerUnit {}

#[derive(Default)]
pub(crate) struct Camera2DSyncScratch {
    entities: Vec<Entity>,
}

impl Resource for Camera2DSyncScratch {}

/// Compute the orthographic projection bounds for the given camera + screen +
/// pixels-per-unit. Used both by the projection-sync system and by the
/// `viewport_rect` helper.
///
/// Defended against `zoom = 0.0` (clamped to `EPSILON`) and against
/// `pixels_per_unit = 0.0` (also clamped) so foundation never produces a
/// divide-by-zero.
fn ortho_half_extents(cam2d: &Camera2D, screen: &ScreenSize, ppu: &PixelsPerUnit) -> (f32, f32) {
    let zoom = cam2d.zoom.abs().max(f32::EPSILON);
    let ppu = ppu.0.abs().max(f32::EPSILON);
    let h_pixels = screen.height.max(1) as f32;
    let w_pixels = screen.width.max(1) as f32;
    let half_h = h_pixels / (2.0 * ppu * zoom);
    let aspect = w_pixels / h_pixels;
    let half_w = half_h * aspect;
    (half_w, half_h)
}

/// Per-frame system: for every entity with both `Camera2D` and `Camera3D`,
/// overwrite the `Camera3D`'s projection, priority, and clear color from the
/// `Camera2D`'s data. Existing 3D camera infrastructure handles active-camera
/// selection by highest priority.
///
/// Exclusive (`&mut World`) because we touch multiple components on the same
/// entity set; this matches how `propagate_transforms_2d` is registered.
pub fn sync_camera2d_projection_system(world: &mut acacia_ecs::world::World) {
    use acacia_core::ComponentTypeId;

    let cam2d_tid = ComponentTypeId::of::<Camera2D>();
    let camera_tid = ComponentTypeId::of::<Camera3D>();

    let screen = world
        .get_resource::<ScreenSize>()
        .copied()
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .copied()
        .unwrap_or_default();

    let mut scratch = world
        .remove_resource::<Camera2DSyncScratch>()
        .expect("Camera2DSyncScratch resource missing");
    scratch.entities.clear();
    for table in world.archetypes().tables_iter() {
        if table.has_component(cam2d_tid) && table.has_component(camera_tid) {
            scratch.entities.extend_from_slice(table.entities());
        }
    }

    for entity in scratch.entities.iter().copied() {
        let cam2d = match world.get_component::<Camera2D>(entity) {
            Some(c) => *c,
            None => continue,
        };
        let mut camera = match world.get_component::<Camera3D>(entity) {
            Some(c) => c.clone(),
            None => continue,
        };

        let (half_w, half_h) = ortho_half_extents(&cam2d, &screen, &ppu);
        camera.projection = Projection::Orthographic {
            left: -half_w,
            right: half_w,
            bottom: -half_h,
            top: half_h,
            near: DEFAULT_NEAR,
            far: DEFAULT_FAR,
        };
        camera.priority = cam2d.priority;
        camera.enabled = cam2d.enabled;
        camera.clear_color = cam2d.background_color;
        camera.viewport = cam2d.viewport().sanitized();
        camera.target_texture = cam2d.target_texture;
        camera.culling_mask = cam2d.culling_mask;
        camera.clear_mode = cam2d.clear_mode();

        world.add_component(entity, camera);
    }

    scratch.entities.clear();
    world.insert_resource(scratch);
}

/// Compute the camera's viewport rect in world space.
///
/// Matches the spec formula:
/// `[p.x - w/(2z), p.x + w/(2z)] x [p.y - h/(2z), p.y + h/(2z)]`
/// where `p` is the camera world position, `z` is the effective zoom, and
/// `w/h` are the screen dimensions in world units (i.e., divided by `ppu`).
pub fn viewport_rect(
    cam2d: &Camera2D,
    cam_position: Vec2,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> Rect2 {
    let (half_w, half_h) = ortho_half_extents(cam2d, screen, ppu);
    Rect2::from_center_size(cam_position, Vec2::new(2.0 * half_w, 2.0 * half_h))
}

/// Convert a screen-space point (pixels, origin top-left, +Y down) into a
/// world-space point (origin at camera position, +Y up).
pub fn screen_to_world(
    cam2d: &Camera2D,
    cam_position: Vec2,
    screen_point: Vec2,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> Vec2 {
    let (half_w, half_h) = ortho_half_extents(cam2d, screen, ppu);
    let w = screen.width.max(1) as f32;
    let h = screen.height.max(1) as f32;
    // Map [0, w] x [0, h] to [-half_w, half_w] x [half_h, -half_h] (+Y up).
    let nx = screen_point.x / w * 2.0 - 1.0;
    let ny = 1.0 - screen_point.y / h * 2.0;
    Vec2::new(cam_position.x + nx * half_w, cam_position.y + ny * half_h)
}

/// Convert a world-space point into screen-space pixels (origin top-left, +Y
/// down).
pub fn world_to_screen(
    cam2d: &Camera2D,
    cam_position: Vec2,
    world_point: Vec2,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> Vec2 {
    let (half_w, half_h) = ortho_half_extents(cam2d, screen, ppu);
    let w = screen.width.max(1) as f32;
    let h = screen.height.max(1) as f32;
    let rel = world_point - cam_position;
    let nx = rel.x / half_w;
    let ny = rel.y / half_h;
    Vec2::new((nx + 1.0) * 0.5 * w, (1.0 - ny) * 0.5 * h)
}

/// Compute viewport rect using an entity's `GlobalTransform2D` as the camera
/// position. Convenience helper for systems that already have the global
/// transform handy.
pub fn viewport_rect_from_transform(
    cam2d: &Camera2D,
    transform: &GlobalTransform2D,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> Rect2 {
    viewport_rect(cam2d, transform.position, screen, ppu)
}

/// Return the active `Camera2D`'s `background_color`, picking the entity with
/// the highest `priority`. Returns `None` when no `Camera2D` exists in the
/// world.
///
/// Used by 2D render features writing directly to the swapchain to drive the
/// graph clear color from the active 2D camera. The 3D path's
/// `camera_render_jobs` filters on `(Camera3D, GlobalTransform3D)` — both 3D
/// components — so a 2D-only entity (`Camera2D + GlobalTransform2D`) is not
/// matched and the empty-jobs fallback in `render_pipeline_system` falls back
/// to a default `wgpu::Color::BLACK`. Features that target the swapchain call
/// this helper inside their `build()` to override that default.
pub fn active_camera2d_background(world: &acacia_ecs::world::World) -> Option<[f32; 4]> {
    use acacia_core::ComponentTypeId;

    let cam2d_tid = ComponentTypeId::of::<Camera2D>();
    let mut best: Option<Camera2D> = None;
    for table in world.archetypes().tables_iter() {
        if !table.has_component(cam2d_tid) {
            continue;
        }
        for &entity in table.entities() {
            let Some(cam) = world.get_component::<Camera2D>(entity).copied() else {
                continue;
            };
            if !cam.enabled {
                continue;
            }
            if best
                .as_ref()
                .map(|c| cam.priority > c.priority)
                .unwrap_or(true)
            {
                best = Some(cam);
            }
        }
    }
    best.map(|c| c.background_color)
}

/// Piecewise sRGB → linear conversion (IEC 61966-2-1). Used by 2D render
/// features to convert the sRGB-authored `Camera2D.background_color` into the
/// linear values `wgpu::LoadOp::Clear` expects when the color attachment is
/// an sRGB texture (the swapchain on macOS is `Bgra8UnormSrgb`).
///
/// Identical to the `srgb_to_linear` helper in the sprite shader; kept on the
/// CPU side so we can match the gamma encoding wgpu performs at attachment
/// store time.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Build a wgpu clear color matching the active `Camera2D.background_color`,
/// converted from sRGB to linear so the swapchain (`Bgra8UnormSrgb`) stores
/// the exact authored values. Alpha is passed through unchanged.
///
/// Returns `None` when no `Camera2D` exists — callers should leave the graph's
/// `color_clear` untouched in that case so the surrounding pipeline keeps its
/// default.
pub fn active_camera2d_clear_color(world: &acacia_ecs::world::World) -> Option<wgpu::Color> {
    let bg = active_camera2d_background(world)?;
    Some(wgpu::Color {
        r: srgb_to_linear(bg[0]) as f64,
        g: srgb_to_linear(bg[1]) as f64,
        b: srgb_to_linear(bg[2]) as f64,
        a: bg[3] as f64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn vec2_approx_eq(a: Vec2, b: Vec2) -> bool {
        approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
    }

    #[test]
    fn default_camera2d_matches_spec() {
        let c = Camera2D::default();
        assert_eq!(c.zoom, 1.0);
        assert_eq!(c.background_color, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(c.priority, 0);
        assert!(c.enabled);
    }

    #[test]
    fn default_constants_match_spec() {
        assert_eq!(DEFAULT_NEAR, -1000.0);
        assert_eq!(DEFAULT_FAR, 1000.0);
        assert_eq!(DEFAULT_ZOOM, 1.0);
        assert_eq!(DEFAULT_PIXELS_PER_UNIT, 100.0);
    }

    #[test]
    fn sync_camera2d_projection_reuses_entity_scratch() {
        let mut world = acacia_ecs::World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<Camera3D>("Camera3D");
        world.insert_resource(ScreenSize {
            width: 800,
            height: 600,
        });
        world.insert_resource(PixelsPerUnit(100.0));
        world.insert_resource(Camera2DSyncScratch::default());

        let mut first = None;
        for index in 0..32 {
            let entity = world.spawn();
            if first.is_none() {
                first = Some(entity);
            }
            world.add_component(
                entity,
                Camera2D {
                    priority: index,
                    ..Default::default()
                },
            );
            world.add_component(entity, Camera3D::default());
        }

        sync_camera2d_projection_system(&mut world);
        let capacity = world.resource::<Camera2DSyncScratch>().entities.capacity();
        assert!(capacity >= 32);
        assert!(world.resource::<Camera2DSyncScratch>().entities.is_empty());

        let first_camera = world.get_component::<Camera3D>(first.unwrap()).unwrap();
        assert!(matches!(
            first_camera.projection,
            Projection::Orthographic { .. }
        ));

        sync_camera2d_projection_system(&mut world);
        let scratch = world.resource::<Camera2DSyncScratch>();
        assert_eq!(scratch.entities.capacity(), capacity);
        assert!(scratch.entities.is_empty());
    }

    #[test]
    fn camera2d_sources_into_collects_enabled_camera_sources() {
        let mut world = acacia_ecs::World::new();
        world.register_component::<Camera2D>("Camera2D");
        let disabled = world.spawn();
        let enabled = world.spawn();
        world.add_component(
            disabled,
            Camera2D {
                enabled: false,
                ..Default::default()
            },
        );
        world.add_component(
            enabled,
            Camera2D {
                priority: 12,
                culling_mask: 7,
                target_texture: 99,
                viewport: [0.25, 0.0, 0.5, 1.0],
                clear_mode: CameraClearMode::DepthOnly as u8,
                ..Default::default()
            },
        );

        let mut sources = Vec::new();
        camera2d_sources_into(&world, &mut sources);

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].entity, enabled);
        assert_eq!(sources[0].kind, CameraSourceKind::Camera2D);
        assert_eq!(sources[0].priority, 12);
        assert_eq!(sources[0].clear_mode, CameraClearMode::DepthOnly);
        assert_eq!(sources[0].culling_mask, 7);
        assert_eq!(sources[0].target_texture, Some(99));
    }

    #[test]
    fn camera2d_sources_into_replaces_synced_camera3d_source() {
        let mut world = acacia_ecs::World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<Camera3D>("Camera3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera2D {
                priority: 3,
                ..Default::default()
            },
        );
        world.add_component(entity, Camera3D::default());

        let mut sources = vec![CameraRenderSource::from_camera3d(
            entity,
            world.get_component::<Camera3D>(entity).unwrap(),
        )];
        camera2d_sources_into(&world, &mut sources);

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].entity, entity);
        assert_eq!(sources[0].kind, CameraSourceKind::Camera2D);
        assert_eq!(sources[0].priority, 3);
    }

    #[test]
    fn camera2d_sources_into_removes_disabled_synced_camera3d_source() {
        let mut world = acacia_ecs::World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<Camera3D>("Camera3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera2D {
                enabled: false,
                ..Default::default()
            },
        );
        world.add_component(entity, Camera3D::default());

        let mut sources = vec![CameraRenderSource::from_camera3d(
            entity,
            world.get_component::<Camera3D>(entity).unwrap(),
        )];
        camera2d_sources_into(&world, &mut sources);

        assert!(sources.is_empty());
    }

    #[test]
    fn collect_camera_sources_uses_registered_camera2d_provider() {
        let mut world = acacia_ecs::World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<Camera3D>("Camera3D");
        world.insert_resource(acacia_render::CameraSourceProviders::new());
        world
            .resource_mut::<acacia_render::CameraSourceProviders>()
            .register(camera2d_sources_into);
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera2D {
                priority: 4,
                ..Default::default()
            },
        );
        world.add_component(entity, Camera3D::default());

        let sources = acacia_render::collect_camera_sources(&world);

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].entity, entity);
        assert_eq!(sources[0].kind, CameraSourceKind::Camera2D);
        assert_eq!(sources[0].priority, 4);
    }

    #[test]
    fn viewport_rect_matches_spec_formula() {
        // zoom=2, ppu=100, screen=(800,600), camera at (10,20).
        // half_w = 800 / (2*100*2) = 2.0
        // half_h = 600 / (2*100*2) = 1.5
        // Wait — formula uses half_h = screen.height / (2*ppu*zoom), then
        // half_w = half_h * aspect.
        // half_h = 600 / (2*100*2) = 1.5
        // aspect = 800 / 600 = 1.333..
        // half_w = 1.5 * 1.333 = 2.0
        // rect: [10-2, 10+2] x [20-1.5, 20+1.5] = [8,12] x [18.5, 21.5]
        let cam = Camera2D {
            zoom: 2.0,
            ..Default::default()
        };
        let r = viewport_rect(
            &cam,
            Vec2::new(10.0, 20.0),
            &ScreenSize {
                width: 800,
                height: 600,
            },
            &PixelsPerUnit(100.0),
        );
        assert!(vec2_approx_eq(r.min, Vec2::new(8.0, 18.5)));
        assert!(vec2_approx_eq(r.max, Vec2::new(12.0, 21.5)));
    }

    #[test]
    fn viewport_rect_zoom_zero_is_finite() {
        // Spec failure mode: zoom = 0 must not panic and must produce a
        // finite rect.
        let cam = Camera2D {
            zoom: 0.0,
            ..Default::default()
        };
        let r = viewport_rect(
            &cam,
            Vec2::ZERO,
            &ScreenSize {
                width: 800,
                height: 600,
            },
            &PixelsPerUnit(100.0),
        );
        assert!(r.min.x.is_finite() && r.min.y.is_finite());
        assert!(r.max.x.is_finite() && r.max.y.is_finite());
    }

    #[test]
    fn viewport_rect_ppu_zero_is_finite() {
        let cam = Camera2D::default();
        let r = viewport_rect(
            &cam,
            Vec2::ZERO,
            &ScreenSize {
                width: 800,
                height: 600,
            },
            &PixelsPerUnit(0.0),
        );
        assert!(r.min.x.is_finite() && r.min.y.is_finite());
        assert!(r.max.x.is_finite() && r.max.y.is_finite());
    }

    #[test]
    fn screen_world_round_trip_center() {
        // The screen center maps to the camera position.
        let cam = Camera2D::default();
        let screen = ScreenSize {
            width: 800,
            height: 600,
        };
        let ppu = PixelsPerUnit(100.0);
        let world = screen_to_world(
            &cam,
            Vec2::new(5.0, 7.0),
            Vec2::new(400.0, 300.0),
            &screen,
            &ppu,
        );
        assert!(vec2_approx_eq(world, Vec2::new(5.0, 7.0)));

        let screen_back = world_to_screen(
            &cam,
            Vec2::new(5.0, 7.0),
            Vec2::new(5.0, 7.0),
            &screen,
            &ppu,
        );
        assert!(vec2_approx_eq(screen_back, Vec2::new(400.0, 300.0)));
    }

    #[test]
    fn screen_world_round_trip_offset_point() {
        let cam = Camera2D::default();
        let screen = ScreenSize {
            width: 800,
            height: 600,
        };
        let ppu = PixelsPerUnit(100.0);
        let cam_pos = Vec2::new(5.0, 7.0);
        let world_pt = Vec2::new(6.0, 8.0);
        let screen_pt = world_to_screen(&cam, cam_pos, world_pt, &screen, &ppu);
        let world_back = screen_to_world(&cam, cam_pos, screen_pt, &screen, &ppu);
        assert!(vec2_approx_eq(world_back, world_pt));
    }
}
