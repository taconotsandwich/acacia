use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, Commands, Component, WorldTransform3D};
use acacia_loader::Handle;
use acacia_mesh::{LodLevel, Mesh};

use crate::camera_selection3d::ExclusiveCamera3D;
use crate::camera3d::{Camera3D, ProjectionType};
use crate::components::MeshFilter;
use crate::visibility::{VisibilityBitset3D, render_bounding_sphere};
use acacia_core::{AssetId, Entity, Resource};
use acacia_render::frame_target::FrameTarget;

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
/// to level 1 when the mesh carries no threshold of its own for that boundary.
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

/// Pixel screen size at which the transition from `level` to `level + 1` is
/// centred for a mesh whose LOD table is `levels`.
///
/// `levels[L]` describes the geometry `MeshFilter::lod_mesh(L + 1)` draws, and
/// its `screen_threshold` is the fraction of the viewport height below which
/// it takes over from the finer level (the primary mesh for `levels[0]`), so
/// the pixel threshold is that fraction of `viewport_height`. A boundary the
/// table does not cover uses the geometric [`lod_threshold`].
fn boundary_threshold(levels: &[LodLevel], level: u8, viewport_height: f32) -> f32 {
    levels
        .get(usize::from(level))
        .map_or_else(|| lod_threshold(level), |lod| lod.screen_threshold * viewport_height)
}

/// Resolve which LOD level should be active for `screen_size`, taking the
/// previously selected `previous` level and a `hysteresis_factor` into account.
/// `threshold(L)` is the pixel screen size at which the boundary from level
/// `L` to `L + 1` is centred.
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
    threshold: impl Fn(u8) -> f32,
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
        let high = threshold(level) * (1.0 - hysteresis);
        if screen_size < high {
            level += 1;
        } else {
            break;
        }
    }
    while level > 0 {
        let low = threshold(level - 1) * (1.0 + hysteresis);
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
        let center = threshold(level);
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
    let rect = acacia_render::engine::viewport_pixel_rect(
        camera.viewport,
        frame_target.width.max(1),
        frame_target.height.max(1),
    );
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
/// has no LOD references are only read, so they do not count as changed.
pub fn lod_bridge_system(mut mesh_filters: Query<'_, &mut MeshFilter, Active>) {
    for mut filter in mesh_filters.iter_mut() {
        // Runtime meshes carry no LOD hierarchy.
        if filter.runtime_mesh.is_some() {
            continue;
        }
        // Idempotent: never overwrite handles that are already wired.
        if !filter.lod_meshes.is_empty() {
            continue;
        }

        // Need the loaded base mesh to read its LOD reference count.
        let Some(mesh) = filter.mesh.get() else {
            continue;
        };
        let lod_count = acacia_mesh::engine::lods(&mesh).len();
        if lod_count == 0 {
            continue;
        }

        let base_id = filter.mesh.id();
        filter.lod_meshes = (0..lod_count)
            .map(|i| Handle::<Mesh>::new(AssetId::subasset(base_id, &format!("lod/{i}"))))
            .collect();
    }
}

type LodEntityQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static WorldTransform3D,
        &'static MeshFilter,
        Option<&'static LodIndex>,
        Option<&'static LodCrossfade>,
        Option<&'static crate::SkinnedMeshRenderer>,
    ),
    Active,
>;

/// LOD selection system. Runs in PreRender after frustum culling.
///
/// For each visible entity with LOD meshes, computes the screen-space
/// projected size, compares it with the primary mesh's own LOD thresholds
/// (the geometric defaults for boundaries it has none for) and writes a
/// `LodIndex` (and, while inside the hysteresis band, a `LodCrossfade`)
/// describing which alternative mesh the renderer should draw on the next
/// frame. Each is written only when it differs from the one the entity
/// holds. A skinned entity switches levels without a crossfade: its
/// deformed vertices belong to one level, so its `LodCrossfade` stays zero.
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
    cameras: Query<'_, (Entity, &Camera3D, &WorldTransform3D), Active>,
    exclusive: Option<Res<'_, ExclusiveCamera3D>>,
    entities: LodEntityQuery<'_>,
    visibility: Res<VisibilityBitset3D>,
    config: Res<LodConfig>,
    frame_target: Option<Res<'_, FrameTarget>>,
    mut commands: Commands<'_>,
) {
    let Some(frame_target) = frame_target else {
        return;
    };

    let Some((_, camera, cam_transform)) = cameras
        .iter()
        .filter(|(entity, _, _)| ExclusiveCamera3D::admits(exclusive.as_deref(), *entity))
        .max_by_key(|(_, c, _)| c.priority)
    else {
        return;
    };

    let fov_y = match camera.projection_type {
        ProjectionType::Perspective { .. } => camera.lens.field_of_view,
        _ => return,
    };

    let cam_pos = cam_transform.position();
    let viewport_height = camera_viewport_height(camera, &frame_target);

    for (entity, transform, mesh_filter, current, current_fade, skinned) in entities.iter() {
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
        let (center, radius) = render_bounding_sphere(&mesh.bounds(), transform, skinned);

        // Level 0 draws the primary mesh and each LOD mesh adds a level.
        let lod_count = (mesh_filter.lod_meshes.len() + 1).min(u8::MAX as usize) as u8;

        let distance = (center - cam_pos.to_glam()).length();
        let screen_size = lod_screen_size(radius, distance, fov_y, viewport_height);

        let previous = current.map(|c| c.0).unwrap_or(0);
        let (level, crossfade) =
            select_lod_level(screen_size, lod_count, previous, config.hysteresis_factor, |level| {
                boundary_threshold(acacia_mesh::engine::lods(&mesh), level, viewport_height)
            });

        // A level or a fade the entity already holds is left alone, so an
        // entity the camera sees as before does not count as changed.
        if current.map(|current| current.0) != Some(level) {
            commands.insert(entity, LodIndex(level));
        }
        let fade = if skinned.is_some() { 0.0 } else { crossfade };
        if current_fade.map(|current| current.0.to_bits()) != Some(fade.to_bits()) {
            commands.insert(entity, LodCrossfade(fade));
        }
    }
}

#[cfg(test)]
#[path = "tests/lod/mod.rs"]
mod tests;
