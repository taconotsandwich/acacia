use acacia_core::Resource;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Commands, Component, GlobalTransform3D};

use crate::camera::{Camera3D, Projection};
use crate::components::MeshFilter;
use crate::visibility::{bounding_sphere, VisibilityBitset};
use acacia_core::Entity;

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

/// LOD selection system. Runs in PreRender after frustum culling.
///
/// For each visible entity with LOD meshes, computes the screen-space
/// projected size and writes a `LodIndex` (and, while inside the hysteresis
/// band, a `LodCrossfade`) describing which alternative mesh the renderer
/// should draw on the next frame.
pub fn lod_select_system(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D)>,
    entities: Query<'_, (Entity, &GlobalTransform3D, &MeshFilter, Option<&LodIndex>)>,
    visibility: Res<VisibilityBitset>,
    config: Res<LodConfig>,
    mut commands: Commands<'_>,
) {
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
    let viewport_height = 1080.0;

    for (entity, transform, mesh_filter, current) in entities.iter() {
        if !visibility.test(entity.index()) {
            continue;
        }

        if mesh_filter.lod_meshes.is_empty() {
            continue;
        }

        let lod_count = mesh_filter.lod_meshes.len().min(u8::MAX as usize) as u8;
        let radius = mesh_filter
            .mesh
            .get()
            .map(|mesh| bounding_sphere(&mesh.bounds, transform).1)
            .unwrap_or(1.0);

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
        use crate::camera::{Camera, Projection};
        use crate::components::MeshFilter;
        use crate::visibility::VisibilityBitset;
        use acacia_core::AssetId;
        use acacia_ecs::{GlobalTransform3D, IntoSystem, System, World};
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
            };
            let handle = Handle::new(AssetId::new());
            handle.set_loading();
            handle.set_loaded(mesh);
            handle
        }

        let mut world = World::new();
        world.register_component::<Camera>("Camera");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<MeshFilter>("MeshFilter");
        world.register_component::<LodIndex>("LodIndex");
        world.register_component::<LodCrossfade>("LodCrossfade");
        world.insert_resource(VisibilityBitset::new());
        world.insert_resource(LodConfig::default());

        let camera = world.spawn();
        world.add_component(
            camera,
            Camera {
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
}
