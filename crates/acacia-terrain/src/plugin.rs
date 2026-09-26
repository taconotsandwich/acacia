//! Plugin wiring for the terrain runtime.
//!
//! Spec the design notes §4 ("ECS Integration") and §6 ("Streaming").
//!
//! [`TerrainPlugin`] is the data + simulation half of the engine
//! integration. It is responsible for:
//!
//! - registering the [`Terrain3D`], [`TerrainStreamingSource`], [`TerrainTile`],
//!   [`TerrainCollider`], and [`Collider3D`] components so scene-loaded
//!   entities can carry them and the collider-sync system can attach a
//!   Rapier heightfield even when `PhysicsPlugin3D` is omitted (spec §4
//!   table makes `PhysicsPlugin3D` a soft dep);
//! - registering [`TileDataLoader`] with the shared
//!   [`AssetServer`] so the asset pipeline can resolve baked
//!   `*.terrain-tile` imports;
//! - scheduling [`terrain_streaming_system`] (camera-driven tile
//!   load/unload) and [`sync_terrain_colliders_system`] (Rapier
//!   heightfield insert/remove) in [`Phase::EarlyUpdate`], per spec
//!   §4 "Phase Placement". `TerrainUploadSystem` and
//!   `TerrainClipmapSystem` land in `PreRender` with the render slice.
//!
//! The GPU half (render passes, debug LOD overlay) lives in
//! `TerrainRenderPlugin`, which lands in the render slice.
//!
//! ## System ordering
//!
//! Both systems are registered through [`App::add_exclusive_system`],
//! which the schedule serialises in insertion order within the same
//! phase (see `crates/acacia-ecs/src/schedule/`). The streaming system
//! is added first so the collider sync observes any state transitions
//! it produces on the same frame.
//!
//! ## Streaming sources
//!
//! Authoritative player/pawn entities carry [`TerrainStreamingSource`]. A
//! runtime-only server streams around every enabled source and streams nothing
//! while none exist.
//!
//! [`Collider3D`]: acacia_physics3d::Collider3D

use acacia_app::{App, Plugin};
use acacia_ecs::{GlobalTransform3D, IncludeInactive, Phase, World};
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;
#[cfg(feature = "physics-3d")]
use acacia_physics3d::{Collider3D, ColliderProps3D, Layers3D};
use glam::Vec3;

#[cfg(feature = "authoring")]
use crate::authoring::persist_tile_edits_system;
use crate::components::{Terrain3D, TerrainStreamingSource, TerrainTile};
use crate::node_descriptor::register_terrain_descriptor;
#[cfg(feature = "physics-3d")]
use crate::physics::{sync_terrain_colliders_system, TerrainCollider};
#[cfg(feature = "runtime-render")]
use crate::streaming::TerrainGpuReleaseQueue;
use crate::streaming::{
    despawn_orphaned_terrain_tiles_system, terrain_streaming_system_with_sources,
};
use crate::tile_loader::TileDataLoader;

/// Engine plugin registering the terrain runtime's components, asset
/// loaders, and ECS systems.
///
/// Depends on [`acacia_loader::AssetLoaderPlugin`] for the
/// [`AssetServer`] resource. Should be added after `AssetLoaderPlugin`
/// and `PhysicsPlugin3D` (so the [`Collider3D`] component type is already
/// registered) but before any system that consumes loaded
/// [`TerrainData`].
///
/// [`Collider3D`]: acacia_physics3d::Collider3D
/// [`TerrainData`]: crate::data::TerrainData
pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        // Register components so scene loaders / Bevy-style spawn
        // bundles can attach them. The streaming-system tests do this
        // by hand; at runtime the plugin is the single registration
        // site. `register_component` is idempotent
        // (`World::register_component` calls
        // `ComponentRegistry::get_or_register`), so re-registering
        // `Collider3D` here is safe even when `PhysicsPlugin3D` already
        // owns it — and required when it does not, otherwise
        // `sync_terrain_colliders_system` panics the first time any
        // tile reaches `Active`.
        app.world.register_component::<Terrain3D>("Terrain3D");
        app.world
            .register_component::<TerrainStreamingSource>("TerrainStreamingSource");
        app.world.register_component::<TerrainTile>("TerrainTile");
        // Normally owned by NodePlugin. Registration is idempotent and keeps
        // standalone TerrainPlugin embeddings able to query source transforms.
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        // Collider3D component registration + the collider-sync system
        // itself only exist when the `physics-3d` feature links
        // `acacia-physics3d` into the build.
        #[cfg(feature = "physics-3d")]
        {
            app.world
                .register_component::<TerrainCollider>("TerrainCollider");
            app.world.register_component::<Collider3D>("Collider3D");
            // `ColliderProps3D` and `Layers3D` are owned by `PhysicsPlugin3D`
            // but `register_component` is idempotent, and the terrain
            // collider sync system writes both onto each tile entity
            // when its state becomes `Active` (per spec §7 `[physics]`).
            // Registering here keeps tests + plugin-less embeddings
            // working when `PhysicsPlugin3D` is absent.
            app.world
                .register_component::<ColliderProps3D>("ColliderProps3D");
            app.world.register_component::<Layers3D>("Layers3D");
        }

        // Node-file descriptor registration. Silently no-op when the
        // `NodeComponentRegistry` resource isn't present — e.g. headless
        // tests that don't need `.node` round-trip (mirrors the
        // sprite/tilemap plugin pattern).
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_terrain_descriptor(registry);
        }

        // Register asset loaders. The shared `AssetServer` is created
        // by `AssetLoaderPlugin`; if a downstream embedder forgets to
        // add it we log and skip registration rather than panicking
        // mid-build (mirrors `TilemapRenderPlugin`'s pattern).
        if app.world.get_resource::<AssetServer>().is_none() {
            tracing::warn!(
                "TerrainPlugin: AssetServer resource missing; \
                 TileDataLoader will not be \
                 registered. Add `AssetLoaderPlugin` before \
                 `TerrainPlugin`."
            );
        } else {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(TileDataLoader);
        }

        // The queue exists only when a GPU store exists to drain it. A
        // runtime-only dedicated server skips the resource entirely, so tile
        // eviction remains allocation-free instead of accumulating inert
        // release records for the life of the process.
        #[cfg(feature = "runtime-render")]
        if app.world.get_resource::<TerrainGpuReleaseQueue>().is_none() {
            app.add_resource(TerrainGpuReleaseQueue::default());
        }

        // Spec §4 "Phase Placement" pins both systems to `EarlyUpdate`
        // so the rest of the frame (FixedUpdate physics, PreRender
        // upload/clipmap, Render passes) sees a fully-resolved tile
        // residency state. Insertion order within a phase is preserved
        // by the schedule, so the collider sync observes the
        // streaming-system's transitions on the same frame.
        //
        // Cleanup is scheduled first so the streaming system does not
        // observe (or spawn over) orphan tiles produced by a despawn
        // in the previous frame.
        app.add_exclusive_system(Phase::EarlyUpdate, despawn_orphaned_terrain_tiles_system);
        app.add_exclusive_system(Phase::EarlyUpdate, terrain_streaming_with_sources);
        #[cfg(feature = "physics-3d")]
        app.add_exclusive_system(Phase::EarlyUpdate, sync_terrain_colliders_system);
        // Persist authoring edits to disk on stroke end. Reads the
        // same `pending_collider_rebuild` latch as
        // `sync_terrain_colliders_system` — the two are independent
        // (disjoint writes), so ordering is irrelevant. Gated by
        // `StreamingConfig::auto_save` (default off) so production
        // play-mode never touches disk; the editor flips the flag.
        #[cfg(feature = "authoring")]
        app.add_exclusive_system(Phase::EarlyUpdate, persist_tile_edits_system);
    }
}

/// ECS adapter for [`terrain_streaming_system_with_sources`].
fn terrain_streaming_with_sources(world: &mut World) {
    let sources = terrain_streaming_source_positions(world);
    terrain_streaming_system_with_sources(world, &sources);
}

fn terrain_streaming_source_positions(world: &World) -> Vec<Vec3> {
    let mut sources = Vec::new();
    world.query_each::<(&TerrainStreamingSource, &GlobalTransform3D), IncludeInactive, ()>(
        |(_, (source, transform))| {
            if source.enabled && transform.position.is_finite() {
                sources.push(transform.position);
            }
        },
    );
    sources
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
