use acacia_core::Resource;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, Commands, Component, GlobalTransform3D};
use acacia_loader::Handle;
use acacia_mesh::Mesh;

use crate::camera::{Camera3D, Projection};
use crate::components::MeshFilter;
use crate::frame_target::FrameTarget;
use crate::visibility::{bounding_sphere, VisibilityBitset};
use acacia_core::{AssetId, Entity};

/// Component storing the selected LOD level for an entity.
#[derive(Debug, Clone, Copy, Component, Default, PartialEq, Eq)]
pub struct LodIndex(pub u8);

/// Component storing the LOD crossfade factor for an entity.
///
/// A value in `[0.0, 1.0]` where `0.0` means the entity is rendered fully on
/// its current `LodIndex`, and values approaching `1.0` mean it is
/// transitioning toward `LodIndex + 1`. The crossfade factor is non-zero only
/// while the entity is inside the hysteresis band straddling the level
/// boundary; outside the band the value is `0.0`.
#[derive(Debug, Clone, Copy, Component, Default, PartialEq)]
pub struct LodCrossfade(pub f32);

/// Pixel screen-size threshold (vertical) below which LOD level 0 transitions
/// to level 1.
///
/// Subsequent level thresholds are derived geometrically by multiplying with
/// [`LOD_CROSSOVER_RATIO`], so level `L` is selected while the projected
/// screen size is above `LOD0_SCREEN_THRESHOLD * LOD_CROSSOVER_RATIO.powi(L)`.
pub const LOD0_SCREEN_THRESHOLD: f32 = 256.0;

/// Geometric crossover ratio between successive LOD thresholds. A value of
/// `0.5` means each LOD level kicks in at half the screen size of the
/// previous one (a doubling of distance for a constant radius).
pub const LOD_CROSSOVER_RATIO: f32 = 0.5;

/// Configuration for the LOD selection system.
pub struct LodConfig {
    /// Hysteresis factor to prevent LOD oscillation at boundary distances.
    /// A value of 0.05 means 5% hysteresis band.
    pub hysteresis_factor: f32,
}

impl Resource for LodConfig {}

impl Default for LodConfig {
    fn default() -> Self {
        Self {
            hysteresis_factor: 0.05,
        }
    }
}

/// Compute the screen-space projected size of a sphere.
///
/// Returns the pixel height that the sphere covers on screen.
/// This is a pure function used by the LOD selection system.
///
/// # Arguments
/// * `radius` - World-space bounding sphere radius
/// * `distance` - Distance from camera to sphere center
/// * `fov_y` - Vertical field of view in radians
/// * `viewport_height` - Viewport height in pixels
pub fn lod_screen_size(radius: f32, distance: f32, fov_y: f32, viewport_height: f32) -> f32 {
    if distance <= 0.0 {
        return viewport_height;
    }
    let projected = radius / (distance * (fov_y * 0.5).tan());
    projected * viewport_height
}

/// Compute the upper-bound screen-size threshold for a given LOD level.
///
/// The threshold marks the screen size at which a transition from level `L`
/// to level `L + 1` is centered. Concretely, `lod_threshold(L)` is the
/// screen size at which an entity at level `L` would normally begin moving
/// down to level `L + 1`.
fn lod_threshold(level: u8) -> f32 {
    LOD0_SCREEN_THRESHOLD * LOD_CROSSOVER_RATIO.powi(level as i32)
}

/// Resolve which LOD level should be active for `screen_size`, taking the
/// previously selected `previous` level and a `hysteresis_factor` into account.
///
/// Returns `(level, crossfade)`. The crossfade factor is non-zero only while
/// the entity is inside the hysteresis band around the boundary that sits at
/// or below the returned level. A factor of `0.0` means "fully on level",
/// while values close to `1.0` mean "almost entirely transitioned to the next
/// (lower-detail) level".
fn select_lod_level(
    screen_size: f32,
    lod_count: u8,
    previous: u8,
    hysteresis_factor: f32,
) -> (u8, f32) {
    let max_level = lod_count.saturating_sub(1);
    if max_level == 0 {
        return (0, 0.0);
    }
    let hysteresis = hysteresis_factor.max(0.0);
    let previous = previous.min(max_level);

    // 1. Settle on the new level using hysteresis around the previous level's
    //    boundary. Going down (lower detail) requires the screen size to fall
    //    below the inner edge of the band; going up requires it to rise above
    //    the outer edge.
    let mut level = previous;
    while level < max_level {
        let high = lod_threshold(level) * (1.0 - hysteresis);
        if screen_size < high {
            level += 1;
        } else {
            break;
        }
    }
    while level > 0 {
        let low = lod_threshold(level - 1) * (1.0 + hysteresis);
        if screen_size > low {
            level -= 1;
        } else {
            break;
        }
    }

    // 2. Compute the crossfade factor against the boundary below the chosen
    //    level. Inside the band the entity is partially blended with the next
    //    LOD; outside the band crossfade is exactly zero.
    let crossfade = if level < max_level {
        let center = lod_threshold(level);
        let high = center * (1.0 + hysteresis);
        let low = center * (1.0 - hysteresis);
        if screen_size >= high {
            0.0
        } else if screen_size <= low {
            1.0
        } else {
            ((high - screen_size) / (high - low)).clamp(0.0, 1.0)
        }
    } else {
        0.0
    };

    (level, crossfade)
}

/// Resolve the pixel viewport height for a camera given the current frame
/// target. Combines the camera's normalized viewport (after sanitization) with
/// the frame target's pixel extent so split-screen cameras get an accurate
/// height.
fn camera_viewport_height(camera: &Camera3D, frame_target: &FrameTarget) -> f32 {
    let rect = camera
        .viewport
        .pixel_rect(frame_target.width.max(1), frame_target.height.max(1));
    rect.height.max(1) as f32
}

/// Spawn-time bridge that wires a `MeshFilter`'s per-LOD mesh handles from the
/// reference-only LOD table embedded in its loaded base mesh.
///
/// Mesh import emits each LOD level as its own subasset and stores only a
/// lightweight reference table on the base mesh (see the ACM4 format and the
/// glTF importer). The base mesh therefore reports the LOD count via
/// `mesh.lods.len()` but carries no per-LOD geometry. This system reconstructs
/// the per-LOD asset ids deterministically with [`AssetId::subasset`] -- the
/// exact derivation the importer used -- and fills `MeshFilter.lod_meshes`
/// with handles to them.
///
/// It runs before [`lod_select_system`], which needs `lod_meshes` populated to
/// pick a level. The pass is idempotent: entities whose `lod_meshes` are
/// already populated, whose base mesh has not loaded yet, or whose base mesh
/// has no LOD references are left untouched.
pub fn lod_bridge_system(mut mesh_filters: Query<'_, &mut MeshFilter, Active>) {
    for filter in mesh_filters.iter_mut() {
        // Idempotent: never overwrite handles that are already wired.
        if !filter.lod_meshes.is_empty() {
            continue;
        }

        // Need the loaded base mesh to read its LOD reference count.
        let Some(mesh) = filter.mesh.get() else {
            continue;
        };
        let lod_count = mesh.lods.len();
        if lod_count == 0 {
            continue;
        }

        let base_id = filter.mesh.id();
        filter.lod_meshes = (0..lod_count)
            .map(|i| Handle::<Mesh>::new(AssetId::subasset(base_id, &format!("lod/{i}"))))
            .collect();
    }
}

/// LOD selection system. Runs in PreRender after frustum culling.
///
/// For each visible entity with LOD meshes, computes the screen-space
/// projected size and writes a `LodIndex` (and, while inside the hysteresis
/// band, a `LodCrossfade`) describing which alternative mesh the renderer
/// should draw on the next frame.
///
/// The world-space bounding sphere radius is read from the entity's primary
/// mesh asset; entities whose mesh handle has not finished loading are skipped
/// for the current frame and no LOD components are written for them. The pixel
/// viewport height is resolved from the active camera's normalized viewport
/// applied to the [`FrameTarget`] resource; when no frame target is present
/// (headless tests, bare ECS harnesses) the system skips LOD selection
/// entirely for the frame -- no [`LodIndex`] or [`LodCrossfade`] writes are
/// produced.
pub fn lod_select_system(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D), Active>,
    entities: Query<'_, (Entity, &GlobalTransform3D, &MeshFilter, Option<&LodIndex>), Active>,
    visibility: Res<VisibilityBitset>,
    config: Res<LodConfig>,
    frame_target: Option<Res<'_, FrameTarget>>,
    mut commands: Commands<'_>,
) {
    let Some(frame_target) = frame_target else {
        return;
    };

    let Some((camera, cam_transform)) = cameras
        .iter()
        .filter(|(c, _)| c.enabled)
        .max_by_key(|(c, _)| c.priority)
    else {
        return;
    };

    let fov_y = match camera.projection {
        Projection::Perspective { fov_y, .. } => fov_y,
        _ => return,
    };

    let cam_pos = cam_transform.position;
    let viewport_height = camera_viewport_height(camera, &frame_target);

    for (entity, transform, mesh_filter, current) in entities.iter() {
        if !visibility.test(entity.index()) {
            continue;
        }

        if mesh_filter.lod_meshes.is_empty() {
            continue;
        }

        // Skip entities whose primary mesh isn't loaded yet: without real
        // bounds we cannot compute a meaningful screen-space radius, and
        // writing a stale LOD index this frame would risk a one-frame pop.
        let Some(mesh) = mesh_filter.mesh.get() else {
            continue;
        };
        let radius = bounding_sphere(&mesh.bounds, transform).1;

        let lod_count = mesh_filter.lod_meshes.len().min(u8::MAX as usize) as u8;

        let distance = (transform.position - cam_pos).length();
        let screen_size = lod_screen_size(radius, distance, fov_y, viewport_height);

        let previous = current.map(|c| c.0).unwrap_or(0);
        let (level, crossfade) =
            select_lod_level(screen_size, lod_count, previous, config.hysteresis_factor);

        commands.insert(entity, LodIndex(level));
        commands.insert(entity, LodCrossfade(crossfade));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_size_decreases_with_distance() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let viewport = 1080.0;
        let radius = 1.0;

        let mut prev = f32::MAX;
        for i in 1..=100 {
            let distance = i as f32;
            let size = lod_screen_size(radius, distance, fov_y, viewport);
            assert!(
                size < prev,
                "screen size should decrease with distance: d={distance}, size={size}, prev={prev}"
            );
            assert!(size > 0.0, "screen size should be positive");
            prev = size;
        }
    }

    #[test]
    fn screen_size_returns_viewport_height_at_zero_distance() {
        let fov_y = std::f32::consts::FRAC_PI_4;
        let viewport = 720.0;
        let result = lod_screen_size(1.0, 0.0, fov_y, viewport);
        assert_eq!(result, viewport);
    }

    #[test]
    fn screen_size_returns_viewport_height_at_negative_distance() {
        let result = lod_screen_size(1.0, -5.0, 1.0, 1080.0);
        assert_eq!(result, 1080.0);
    }

    #[test]
    fn screen_size_approaches_zero_at_large_distance() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let size = lod_screen_size(1.0, 1_000_000.0, fov_y, 1080.0);
        assert!(
            size < 0.01,
            "screen size should approach zero at large distance, got {size}"
        );
    }

    #[test]
    fn screen_size_scales_with_radius() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let viewport = 1080.0;
        let distance = 10.0;
        let size_small = lod_screen_size(1.0, distance, fov_y, viewport);
        let size_large = lod_screen_size(2.0, distance, fov_y, viewport);
        let ratio = size_large / size_small;
        assert!(
            (ratio - 2.0).abs() < 1e-5,
            "screen size should scale linearly with radius, ratio={ratio}"
        );
    }

    #[test]
    fn screen_size_scales_with_viewport_height() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let distance = 10.0;
        let size_720 = lod_screen_size(1.0, distance, fov_y, 720.0);
        let size_1080 = lod_screen_size(1.0, distance, fov_y, 1080.0);
        let ratio = size_1080 / size_720;
        assert!(
            (ratio - 1.5).abs() < 1e-5,
            "screen size should scale with viewport height, ratio={ratio}"
        );
    }

    #[test]
    fn screen_size_many_distances() {
        // Test monotone decreasing property across many distance values
        let fov_y = std::f32::consts::FRAC_PI_3;
        let viewport = 1080.0;
        let radius = 2.5;

        let distances: Vec<f32> = (1..=1000).map(|i| i as f32 * 0.1).collect();
        let mut prev = f32::MAX;
        for &d in &distances {
            let size = lod_screen_size(radius, d, fov_y, viewport);
            assert!(
                size <= prev,
                "monotone decreasing violated at d={d}: size={size} > prev={prev}"
            );
            assert!(size.is_finite(), "size must be finite at d={d}");
            prev = size;
        }
    }

    #[test]
    fn lod_config_default_values() {
        let config = LodConfig::default();
        assert!((config.hysteresis_factor - 0.05).abs() < f32::EPSILON);
    }

    #[test]
    fn lod_index_default() {
        let idx = LodIndex::default();
        assert_eq!(idx.0, 0);
    }

    #[test]
    fn lod_crossfade_default_is_zero() {
        let crossfade = LodCrossfade::default();
        assert_eq!(crossfade.0, 0.0);
    }

    #[test]
    fn select_lod_level_clamps_when_only_one_mesh() {
        let (level, crossfade) = select_lod_level(0.001, 1, 0, 0.05);
        assert_eq!(level, 0);
        assert_eq!(crossfade, 0.0);
    }

    #[test]
    fn select_lod_level_picks_finest_when_close() {
        let very_close = LOD0_SCREEN_THRESHOLD * 4.0;
        let (level, crossfade) = select_lod_level(very_close, 3, 0, 0.05);
        assert_eq!(level, 0);
        assert_eq!(crossfade, 0.0);
    }

    #[test]
    fn select_lod_level_picks_middle_at_intermediate_size() {
        // Land solidly between the level-0 (256) and level-1 (128) boundaries
        // so the entity should select level 1 with three available LODs.
        let between = (LOD0_SCREEN_THRESHOLD + LOD0_SCREEN_THRESHOLD * LOD_CROSSOVER_RATIO) * 0.5;
        let (level, _) = select_lod_level(between, 3, 0, 0.05);
        assert_eq!(level, 1);
    }

    #[test]
    fn select_lod_level_picks_coarsest_when_far() {
        let far = LOD0_SCREEN_THRESHOLD * 0.01;
        let (level, crossfade) = select_lod_level(far, 3, 0, 0.05);
        assert_eq!(level, 2);
        // At the coarsest level there is no further level to crossfade to.
        assert_eq!(crossfade, 0.0);
    }

    #[test]
    fn select_lod_level_emits_crossfade_in_hysteresis_band() {
        // Sit exactly on the level-0/level-1 boundary; crossfade should be a
        // half-blend between the two LODs.
        let hysteresis = 0.1;
        let (level, crossfade) = select_lod_level(LOD0_SCREEN_THRESHOLD, 3, 0, hysteresis);
        assert_eq!(level, 0);
        assert!(
            crossfade > 0.0 && crossfade < 1.0,
            "expected partial crossfade at the boundary, got {crossfade}"
        );
        assert!(
            (crossfade - 0.5).abs() < 1e-4,
            "boundary should sit at the band midpoint, got {crossfade}"
        );
    }

    #[test]
    fn select_lod_level_holds_level_inside_hysteresis_band() {
        // An entity that was on level 1 and is now slightly above the
        // level-0/level-1 boundary must NOT immediately jump back to level 0.
        let hysteresis = 0.1;
        let just_above = LOD0_SCREEN_THRESHOLD * 1.05;
        let (level_from_one, _) = select_lod_level(just_above, 3, 1, hysteresis);
        assert_eq!(
            level_from_one, 1,
            "previous level should stick inside the band"
        );

        // Conversely, an entity that was on level 0 and is now slightly below
        // the boundary must also stick.
        let just_below = LOD0_SCREEN_THRESHOLD * 0.95;
        let (level_from_zero, _) = select_lod_level(just_below, 3, 0, hysteresis);
        assert_eq!(
            level_from_zero, 0,
            "previous level should stick inside the band"
        );
    }

    #[test]
    fn select_lod_level_transitions_after_leaving_band() {
        let hysteresis = 0.1;
        // Leaving the high side of the band sends a previously-on-level-1
        // entity back up to level 0.
        let high_outside = LOD0_SCREEN_THRESHOLD * (1.0 + hysteresis) * 1.01;
        let (level, _) = select_lod_level(high_outside, 3, 1, hysteresis);
        assert_eq!(level, 0);

        // Leaving the low side of the band drops a previously-on-level-0
        // entity to level 1.
        let low_outside = LOD0_SCREEN_THRESHOLD * (1.0 - hysteresis) * 0.99;
        let (level, _) = select_lod_level(low_outside, 3, 0, hysteresis);
        assert_eq!(level, 1);
    }

    #[test]
    fn lod_select_system_writes_index_and_crossfade_for_visible_entity() {
        use crate::camera::{Camera3D, Projection};
        use crate::components::MeshFilter;
        use crate::frame_target::{FrameTarget, FrameTargetKind};
        use crate::visibility::VisibilityBitset;
        use acacia_core::AssetId;
        use acacia_ecs::{GlobalTransform3D, IntoSystem, System, World};
        use acacia_gpu::TextureHandle;
        use acacia_loader::Handle;
        use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
        use glam::{Quat, Vec3};

        fn make_unit_mesh_handle() -> Handle<Mesh> {
            let mesh = Mesh {
                positions: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                uv_sets: Vec::new(),
                colors: Vec::new(),
                tangents: Vec::new(),
                indices: Vec::new(),
                vertex_format: VertexFormat::Position,
                bounds: BoundingBox {
                    min: [-1.0, -1.0, -1.0],
                    max: [1.0, 1.0, 1.0],
                },
                lods: Vec::new(),
            };
            let handle = Handle::new(AssetId::new());
            handle.set_loading();
            handle.set_loaded(mesh);
            handle
        }

        let mut world = World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<MeshFilter>("MeshFilter");
        world.register_component::<LodIndex>("LodIndex");
        world.register_component::<LodCrossfade>("LodCrossfade");
        world.insert_resource(VisibilityBitset::new());
        world.insert_resource(LodConfig::default());
        world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            TextureHandle::PLACEHOLDER,
            1920,
            1080,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        ));

        let camera = world.spawn();
        world.add_component(
            camera,
            Camera3D {
                projection: Projection::Perspective {
                    fov_y: std::f32::consts::FRAC_PI_2,
                    aspect: 1.0,
                    near: 0.1,
                    far: 1000.0,
                },
                priority: 0,
                enabled: true,
                ..Default::default()
            },
        );
        world.add_component(camera, GlobalTransform3D::identity());

        let mesh_handle = make_unit_mesh_handle();
        let lod_handles = vec![
            mesh_handle.clone(),
            mesh_handle.clone(),
            mesh_handle.clone(),
        ];

        let entity = world.spawn();
        world.add_component(
            entity,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, -50.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(
            entity,
            MeshFilter {
                mesh: mesh_handle,
                lod_meshes: lod_handles,
            },
        );
        world
            .resource_mut::<VisibilityBitset>()
            .set(entity.index(), true);

        let mut system = lod_select_system.into_system();
        system.initialize(&mut world);
        system.run(&mut world);
        system.flush_commands(&mut world);

        assert!(
            world.get_component::<LodIndex>(entity).is_some(),
            "LodIndex should be written for visible LOD entity"
        );
        assert!(
            world.get_component::<LodCrossfade>(entity).is_some(),
            "LodCrossfade should be written for visible LOD entity"
        );
    }

    /// Build a world preconfigured for the LOD system: every component the
    /// system queries is registered and the resources it reads are inserted
    /// with sensible defaults.
    #[cfg(test)]
    fn make_lod_world() -> acacia_ecs::World {
        use crate::camera::Camera3D;
        use crate::components::MeshFilter;
        use crate::visibility::VisibilityBitset;

        let mut world = acacia_ecs::World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<MeshFilter>("MeshFilter");
        world.register_component::<LodIndex>("LodIndex");
        world.register_component::<LodCrossfade>("LodCrossfade");
        world.insert_resource(VisibilityBitset::new());
        world.insert_resource(LodConfig::default());
        world
    }

    /// Build a mesh handle with the given AABB and immediately mark it loaded.
    #[cfg(test)]
    fn make_mesh_handle_with_bounds(
        min: [f32; 3],
        max: [f32; 3],
    ) -> acacia_loader::Handle<acacia_mesh::Mesh> {
        use acacia_core::AssetId;
        use acacia_loader::Handle;
        use acacia_mesh::{BoundingBox, Mesh, VertexFormat};

        let mesh = Mesh {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: Vec::new(),
            vertex_format: VertexFormat::Position,
            bounds: BoundingBox { min, max },
            lods: Vec::new(),
        };
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(mesh);
        handle
    }

    /// Spawn a perspective camera with the test FOV at the origin.
    #[cfg(test)]
    fn spawn_test_camera(world: &mut acacia_ecs::World) -> acacia_core::Entity {
        use crate::camera::{Camera3D, Projection};
        use glam::{Quat, Vec3};

        let camera = world.spawn();
        world.add_component(
            camera,
            Camera3D {
                projection: Projection::Perspective {
                    fov_y: std::f32::consts::FRAC_PI_2,
                    aspect: 1.0,
                    near: 0.1,
                    far: 100_000.0,
                },
                priority: 0,
                enabled: true,
                ..Default::default()
            },
        );
        world.add_component(
            camera,
            GlobalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        camera
    }

    /// Spawn a visible LOD entity at the given position, with `lod_count`
    /// LOD slots all pointing at the same `mesh` handle.
    #[cfg(test)]
    fn spawn_visible_lod_entity(
        world: &mut acacia_ecs::World,
        position: glam::Vec3,
        mesh: acacia_loader::Handle<acacia_mesh::Mesh>,
        lod_count: usize,
    ) -> acacia_core::Entity {
        use crate::components::MeshFilter;
        use crate::visibility::VisibilityBitset;
        use glam::{Quat, Vec3};

        let lods = (0..lod_count).map(|_| mesh.clone()).collect();
        let entity = world.spawn();
        world.add_component(
            entity,
            GlobalTransform3D {
                position,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(
            entity,
            MeshFilter {
                mesh,
                lod_meshes: lods,
            },
        );
        world
            .resource_mut::<VisibilityBitset>()
            .set(entity.index(), true);
        entity
    }

    /// Run the LOD selection system once against `world`.
    #[cfg(test)]
    fn run_lod_select(world: &mut acacia_ecs::World) {
        use acacia_ecs::{IntoSystem, System};

        let mut system = lod_select_system.into_system();
        system.initialize(world);
        system.run(world);
        system.flush_commands(world);
    }

    /// Insert a [`FrameTarget`] resource representing a swap-chain of the
    /// requested pixel size.
    #[cfg(test)]
    fn insert_frame_target(world: &mut acacia_ecs::World, width: u32, height: u32) {
        use crate::frame_target::{FrameTarget, FrameTargetKind};
        use acacia_gpu::TextureHandle;

        world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            TextureHandle::PLACEHOLDER,
            width,
            height,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        ));
    }

    #[test]
    fn lod_select_uses_mesh_bounds_radius() {
        // Two entities at the SAME distance with the SAME camera and viewport
        // should land on different LOD levels when their bounding spheres
        // differ. We pick a distance that puts a small (sqrt(3)) sphere into
        // level 2 and a large (sqrt(75) ~ 8.66) sphere into level 0.
        use glam::Vec3;

        let mut world = make_lod_world();
        insert_frame_target(&mut world, 1920, 1080);
        spawn_test_camera(&mut world);

        // FOV pi/2, viewport 1080: projected pixel height ~= radius/distance * 1080.
        // At distance 50, small radius sqrt(3) ~= 1.732 -> ~37.4px -> level 2
        // (below LOD0_SCREEN_THRESHOLD * 0.25 = 64). Large radius sqrt(75) ~=
        // 8.66 -> ~187px -> level 1 with default hysteresis.
        let small_mesh = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let large_mesh = make_mesh_handle_with_bounds([-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]);

        let small = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -50.0), small_mesh, 3);
        let large = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -50.0), large_mesh, 3);

        run_lod_select(&mut world);

        let small_lvl = world
            .get_component::<LodIndex>(small)
            .expect("small entity should have LodIndex")
            .0;
        let large_lvl = world
            .get_component::<LodIndex>(large)
            .expect("large entity should have LodIndex")
            .0;

        assert!(
            small_lvl > large_lvl,
            "smaller bounding sphere should select a coarser LOD level: \
             small={small_lvl}, large={large_lvl}"
        );
    }

    #[test]
    fn lod_select_uses_camera_viewport_height() {
        // Same entity, same distance, same camera projection, different
        // viewport pixel heights: the 720p target must produce smaller screen
        // sizes than the 1080p target and therefore a coarser (higher) LOD
        // level for at least one configuration.
        use glam::Vec3;

        // Pick a distance that lands the entity *just above* the
        // level-1/level-2 boundary at 1080p (with the default hysteresis
        // factor of 5%). At 720p the same entity drops below that boundary
        // and selects level 2.
        //
        // Math sketch: fov pi/2 -> tan(fov/2)=1, so projected screen size is
        // radius/distance * viewport. With unit-bounds mesh radius sqrt(3),
        // distance 12.0 gives ~150 px @ 1080p (above the 128 px L1/L2 limit
        // with hysteresis) and ~100 px @ 720p (below the limit).
        let position = Vec3::new(0.0, 0.0, -12.0);

        let mut world_1080 = make_lod_world();
        insert_frame_target(&mut world_1080, 1920, 1080);
        spawn_test_camera(&mut world_1080);
        let mesh_1080 = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let entity_1080 = spawn_visible_lod_entity(&mut world_1080, position, mesh_1080, 3);
        run_lod_select(&mut world_1080);
        let lvl_1080 = world_1080
            .get_component::<LodIndex>(entity_1080)
            .expect("1080p entity should have LodIndex")
            .0;

        let mut world_720 = make_lod_world();
        insert_frame_target(&mut world_720, 1280, 720);
        spawn_test_camera(&mut world_720);
        let mesh_720 = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let entity_720 = spawn_visible_lod_entity(&mut world_720, position, mesh_720, 3);
        run_lod_select(&mut world_720);
        let lvl_720 = world_720
            .get_component::<LodIndex>(entity_720)
            .expect("720p entity should have LodIndex")
            .0;

        assert!(
            lvl_720 > lvl_1080,
            "smaller viewport must select a coarser LOD level for the same \
             entity at the same distance: lvl_720={lvl_720}, lvl_1080={lvl_1080}"
        );
    }

    #[test]
    fn lod_select_skips_entities_whose_mesh_is_not_yet_loaded() {
        // When the primary mesh handle hasn't finished loading we have no
        // real bounds to compute a screen size from. Rather than fall back
        // to a fake radius and risk a one-frame pop, the system should skip
        // the entity entirely (no LodIndex / LodCrossfade written).
        use crate::components::MeshFilter;
        use crate::visibility::VisibilityBitset;
        use acacia_core::AssetId;
        use acacia_loader::Handle;
        use acacia_mesh::Mesh;
        use glam::{Quat, Vec3};

        let mut world = make_lod_world();
        insert_frame_target(&mut world, 1920, 1080);
        spawn_test_camera(&mut world);

        // Construct a handle that's still loading (no asset attached).
        let loading_handle: Handle<Mesh> = Handle::new(AssetId::new());
        loading_handle.set_loading();
        let lods = (0..3).map(|_| loading_handle.clone()).collect();

        let entity = world.spawn();
        world.add_component(
            entity,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, -50.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(
            entity,
            MeshFilter {
                mesh: loading_handle,
                lod_meshes: lods,
            },
        );
        world
            .resource_mut::<VisibilityBitset>()
            .set(entity.index(), true);

        run_lod_select(&mut world);

        assert!(
            world.get_component::<LodIndex>(entity).is_none(),
            "entity with not-yet-loaded mesh must not receive a LodIndex"
        );
        assert!(
            world.get_component::<LodCrossfade>(entity).is_none(),
            "entity with not-yet-loaded mesh must not receive a LodCrossfade"
        );
    }

    #[test]
    fn lod_bridge_populates_lod_meshes_with_deterministic_handles() {
        // A loaded base mesh carrying N reference-only LOD levels (as produced
        // by ACM4 decode) must drive the bridge to fill `lod_meshes` with N
        // handles whose ids match the deterministic subasset derivation the
        // importer used.
        use crate::components::MeshFilter;
        use acacia_core::AssetId;
        use acacia_ecs::{IntoSystem, System, World};
        use acacia_loader::Handle;
        use acacia_mesh::{BoundingBox, LodLevel, Mesh, VertexFormat};

        fn empty_level(threshold: f32) -> LodLevel {
            LodLevel {
                mesh: Mesh {
                    positions: Vec::new(),
                    normals: Vec::new(),
                    uvs: Vec::new(),
                    uv_sets: Vec::new(),
                    colors: Vec::new(),
                    tangents: Vec::new(),
                    indices: Vec::new(),
                    bounds: BoundingBox {
                        min: [0.0; 3],
                        max: [0.0; 3],
                    },
                    vertex_format: VertexFormat::Position,
                    lods: Vec::new(),
                },
                screen_threshold: threshold,
            }
        }

        // Base mesh with three reference-only LOD levels, marked loaded.
        let base_id = AssetId::new();
        let base_mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [-1.0, -1.0, -1.0],
                max: [1.0, 1.0, 1.0],
            },
            vertex_format: VertexFormat::Position,
            lods: vec![empty_level(0.4), empty_level(0.15), empty_level(0.05)],
        };
        let base_handle: Handle<Mesh> = Handle::new(base_id);
        base_handle.set_loading();
        base_handle.set_loaded(base_mesh);

        let mut world = World::new();
        world.register_component::<MeshFilter>("MeshFilter");
        let entity = world.spawn();
        world.add_component(
            entity,
            MeshFilter {
                mesh: base_handle,
                lod_meshes: Vec::new(),
            },
        );

        let mut system = lod_bridge_system.into_system();
        system.initialize(&mut world);
        system.run(&mut world);
        system.flush_commands(&mut world);

        let filter = world
            .get_component::<MeshFilter>(entity)
            .expect("MeshFilter present");
        assert_eq!(
            filter.lod_meshes.len(),
            3,
            "bridge must add one handle per base LOD reference"
        );
        for (i, handle) in filter.lod_meshes.iter().enumerate() {
            let fragment = format!("lod/{i}");
            assert_eq!(
                handle.id(),
                AssetId::subasset(base_id, &fragment),
                "LOD handle {i} must match the deterministic subasset id"
            );
        }

        // Idempotent: a second run must not alter the already-wired handles.
        let before: Vec<AssetId> = filter.lod_meshes.iter().map(|h| h.id()).collect();
        let mut system = lod_bridge_system.into_system();
        system.initialize(&mut world);
        system.run(&mut world);
        system.flush_commands(&mut world);
        let after: Vec<AssetId> = world
            .get_component::<MeshFilter>(entity)
            .expect("MeshFilter present")
            .lod_meshes
            .iter()
            .map(|h| h.id())
            .collect();
        assert_eq!(before, after, "bridge must be idempotent");
    }

    #[test]
    fn lod_bridge_skips_unloaded_or_lodless_base() {
        // The bridge must leave `lod_meshes` empty when the base mesh has not
        // loaded yet, and when a loaded base mesh carries no LOD references.
        use crate::components::MeshFilter;
        use acacia_core::AssetId;
        use acacia_ecs::{IntoSystem, System, World};
        use acacia_loader::Handle;
        use acacia_mesh::{BoundingBox, Mesh, VertexFormat};

        let mut world = World::new();
        world.register_component::<MeshFilter>("MeshFilter");

        // Entity A: base handle still loading (no asset attached).
        let loading: Handle<Mesh> = Handle::new(AssetId::new());
        loading.set_loading();
        let entity_loading = world.spawn();
        world.add_component(
            entity_loading,
            MeshFilter {
                mesh: loading,
                lod_meshes: Vec::new(),
            },
        );

        // Entity B: loaded base mesh with NO LOD references.
        let no_lods = Mesh {
            positions: vec![[0.0, 0.0, 0.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        };
        let loaded: Handle<Mesh> = Handle::new(AssetId::new());
        loaded.set_loading();
        loaded.set_loaded(no_lods);
        let entity_no_lods = world.spawn();
        world.add_component(
            entity_no_lods,
            MeshFilter {
                mesh: loaded,
                lod_meshes: Vec::new(),
            },
        );

        let mut system = lod_bridge_system.into_system();
        system.initialize(&mut world);
        system.run(&mut world);
        system.flush_commands(&mut world);

        assert!(
            world
                .get_component::<MeshFilter>(entity_loading)
                .unwrap()
                .lod_meshes
                .is_empty(),
            "unloaded base must not get LOD handles"
        );
        assert!(
            world
                .get_component::<MeshFilter>(entity_no_lods)
                .unwrap()
                .lod_meshes
                .is_empty(),
            "base with no LOD references must not get LOD handles"
        );
    }

    #[test]
    fn lod_select_skips_when_no_frame_target() {
        // Headless harnesses and bare ECS worlds may legitimately omit the
        // FrameTarget resource (no swap chain attached). Without a real pixel
        // viewport we cannot compute a meaningful screen-space radius, so the
        // system must skip the frame entirely rather than guess at a stand-in
        // viewport height. The visible LOD entity should NOT receive a
        // LodIndex or LodCrossfade write.
        use glam::Vec3;

        let mut world = make_lod_world();
        spawn_test_camera(&mut world);
        let mesh = make_mesh_handle_with_bounds([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let entity = spawn_visible_lod_entity(&mut world, Vec3::new(0.0, 0.0, -50.0), mesh, 3);

        // Deliberately do NOT insert a FrameTarget resource.
        run_lod_select(&mut world);

        assert!(
            world.get_component::<LodIndex>(entity).is_none(),
            "no FrameTarget: LodIndex must not be written for the visible entity"
        );
        assert!(
            world.get_component::<LodCrossfade>(entity).is_none(),
            "no FrameTarget: LodCrossfade must not be written for the visible entity"
        );
    }
}
