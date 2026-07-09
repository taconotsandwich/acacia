//! Plugin wiring for the terrain runtime.
//!
//! Spec the design notes §4 ("ECS Integration") and §6 ("Streaming").
//!
//! [`TerrainPlugin`] is the data + simulation half of the engine
//! integration. It is responsible for:
//!
//! - registering the [`Terrain`], [`TerrainTile`],
//!   [`TerrainCollider`], and [`Collider3D`] components so scene-loaded
//!   entities can carry them and the collider-sync system can attach a
//!   Rapier heightfield even when `Physics3DPlugin` is omitted (spec §4
//!   table makes `Physics3DPlugin` a soft dep);
//! - registering [`TerrainDataLoader`] and [`TerrainTileDataLoader`]
//!   with the shared [`AssetServer`] so the asset pipeline can resolve
//!   `*.terrain` and `*.terrain-tile` imports;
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
//! ## Camera sourcing
//!
//! `terrain_streaming_system` takes a `Vec3` camera position. The
//! engine's convention (mirrored from
//! `acacia_material::systems::active_camera_settings`) is to pick the
//! highest-priority enabled `Base` camera. The adapter
//! [`terrain_streaming_with_active_camera`] does that lookup and falls
//! back to the world origin if no active camera is registered (e.g. a
//! headless smoke test).
//!
//! [`Collider3D`]: acacia_physics3d::Collider3D

use acacia_app::{App, Plugin};
#[cfg(feature = "runtime-render")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::{Phase, World};
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;
#[cfg(feature = "physics-3d")]
use acacia_physics3d::{Collider3D, ColliderProps3D, Layers3D};
#[cfg(feature = "runtime-render")]
use acacia_render::camera::{Camera3D, CameraRenderType};
use glam::Vec3;

use crate::authoring::persist_tile_edits_system;
use crate::components::{Terrain, TerrainTile};
use crate::loader::TerrainDataLoader;
use crate::node_descriptor::register_terrain_descriptor;
#[cfg(feature = "physics-3d")]
use crate::physics::{sync_terrain_colliders_system, TerrainCollider};
use crate::streaming::{
    despawn_orphaned_terrain_tiles_system, terrain_streaming_system, TerrainGpuReleaseQueue,
};
use crate::tile_loader::TerrainTileDataLoader;

/// Engine plugin registering the terrain runtime's components, asset
/// loaders, and ECS systems.
///
/// Depends on [`acacia_loader::AssetLoaderPlugin`] for the
/// [`AssetServer`] resource. Should be added after `AssetLoaderPlugin`
/// and `Physics3DPlugin` (so the [`Collider3D`] component type is already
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
        // `Collider3D` here is safe even when `Physics3DPlugin` already
        // owns it — and required when it does not, otherwise
        // `sync_terrain_colliders_system` panics the first time any
        // tile reaches `Active`.
        app.world.register_component::<Terrain>("Terrain");
        app.world.register_component::<TerrainTile>("TerrainTile");
        // Collider3D component registration + the collider-sync system
        // itself only exist when the `physics-3d` feature links
        // `acacia-physics` into the build.
        #[cfg(feature = "physics-3d")]
        {
            app.world
                .register_component::<TerrainCollider>("TerrainCollider");
            app.world.register_component::<Collider3D>("Collider");
            // `ColliderProps3D` and `Layers3D` are owned by `Physics3DPlugin`
            // but `register_component` is idempotent, and the terrain
            // collider sync system writes both onto each tile entity
            // when its state becomes `Active` (per spec §7 `[physics]`).
            // Registering here keeps tests + plugin-less embeddings
            // working when `Physics3DPlugin` is absent.
            app.world
                .register_component::<ColliderProps3D>("ColliderProps");
            app.world.register_component::<Layers3D>("Layers");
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
                 TerrainDataLoader/TerrainTileDataLoader will not be \
                 registered. Add `AssetLoaderPlugin` before \
                 `TerrainPlugin`."
            );
        } else {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(TerrainDataLoader);
            server.register_loader(TerrainTileDataLoader);
        }

        // Deferred GPU-slot release queue (see `TerrainGpuReleaseQueue`
        // docs). Installed here, not `TerrainRenderPlugin`, so
        // `despawn_orphaned_terrain_tiles_system` below always has a
        // queue to push into — including in `runtime`-only builds,
        // where nothing ever drains it.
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
        app.add_exclusive_system(Phase::EarlyUpdate, terrain_streaming_with_active_camera);
        #[cfg(feature = "physics-3d")]
        app.add_exclusive_system(Phase::EarlyUpdate, sync_terrain_colliders_system);
        // Persist authoring edits to disk on stroke end. Reads the
        // same `pending_collider_rebuild` latch as
        // `sync_terrain_colliders_system` — the two are independent
        // (disjoint writes), so ordering is irrelevant. Gated by
        // `StreamingConfig::auto_save` (default off) so production
        // play-mode never touches disk; the editor flips the flag.
        app.add_exclusive_system(Phase::EarlyUpdate, persist_tile_edits_system);
    }
}

/// ECS adapter for [`terrain_streaming_system`]. Picks the highest-
/// priority enabled `Base` camera (per the
/// `active_camera_settings` convention in `acacia-material`) and
/// passes its world-space translation as the streaming reference
/// point. Falls back to the world origin if no camera is present.
fn terrain_streaming_with_active_camera(world: &mut World) {
    #[cfg(feature = "runtime-render")]
    let camera_world = active_camera_world_position(world).unwrap_or(Vec3::ZERO);
    // `runtime`-only builds have no `Camera3D` component at all, so
    // there is no active camera to resolve. Streaming still needs a
    // reference point; the world origin matches the "no camera
    // present" fallback used under `runtime-render`.
    #[cfg(not(feature = "runtime-render"))]
    let camera_world = Vec3::ZERO;
    terrain_streaming_system(world, camera_world);
}

/// Resolve the world position of the engine's active base camera.
///
/// Mirrors `acacia_material::systems::active_camera_settings`: among
/// all entities carrying both `Camera3D` and `GlobalTransform3D`, select
/// the enabled `Base` camera with the highest `priority`. Returns
/// `None` if no such camera exists (the streaming system then
/// short-circuits all tiles to `Unloaded`, which is the expected
/// behaviour for editor cameras-not-yet-spawned).
///
/// Tie-break note: strict `>` means equal-priority cameras keep the
/// first one visited. Visit order is archetype-dependent, matching
/// `active_camera_settings`. Authors should disambiguate by assigning
/// distinct priorities; the streaming system's behaviour under ties
/// is intentionally unspecified.
#[cfg(feature = "runtime-render")]
fn active_camera_world_position(world: &World) -> Option<Vec3> {
    let mut best: Option<(i32, Vec3)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled || camera.render_type != CameraRenderType::Base {
            return;
        }
        if best
            .as_ref()
            .is_none_or(|(priority, _)| camera.priority > *priority)
        {
            best = Some((camera.priority, transform.position));
        }
    });
    best.map(|(_, pos)| pos)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_loader::{AssetLoaderPlugin, Handle};
    #[cfg(feature = "runtime-render")]
    use acacia_render::camera::{Camera3D, CameraRenderType};
    use glam::{Quat, UVec2};

    use crate::components::{StreamingConfig, Terrain, TerrainTile, TileState};
    use crate::data::TerrainData;

    // The four helpers below, and the three tests that use them, all
    // drive `terrain_streaming_with_active_camera`'s `Camera3D` /
    // `GlobalTransform3D` lookup path, which only exists under
    // `runtime-render` (see the cfg on `active_camera_world_position`
    // above). `runtime`-only builds exercise the no-camera fallback
    // through `plugin_skips_loader_registration_without_asset_server`
    // and the other camera-free tests below instead.
    #[cfg(feature = "runtime-render")]
    fn make_app() -> App {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(TerrainPlugin);
        // `Parent`/`Children` are normally registered by `NodePlugin`,
        // but we don't depend on it here.
        app.world.register_component::<Children>("Children");
        app.world.register_component::<Parent>("Parent");
        app.world.register_component::<Camera3D>("Camera3D");
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        app
    }

    #[cfg(feature = "runtime-render")]
    fn spawn_camera(app: &mut App, position: Vec3, priority: i32) {
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            Camera3D {
                priority,
                enabled: true,
                render_type: CameraRenderType::Base,
                ..Camera3D::default()
            },
        );
        app.world.add_component(
            entity,
            GlobalTransform3D {
                position,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
    }

    #[cfg(feature = "runtime-render")]
    fn spawn_terrain(app: &mut App, grid: UVec2, tile_world_size: f32) {
        let terrain_entity = app.world.spawn();
        app.world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: Handle::<TerrainData>::new(AssetId::new()),
                grid_size: grid,
                tile_world_size,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: StreamingConfig {
                    load_distance: 1_000.0,
                    hysteresis_margin: 100.0,
                    memory_budget_mb: 512,
                    max_concurrent_loads: 0,
                    mip_streaming: true,
                    auto_save: false,
                },
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
    }

    #[test]
    fn plugin_registers_terrain_components() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(TerrainPlugin);
        // If components are not registered, spawning + add_component
        // panics. Probe with TerrainTile (the simplest one).
        let e = app.world.spawn();
        app.world
            .add_component(e, TerrainTile::unloaded(UVec2::new(0, 0)));
        assert!(app.world.get_component::<TerrainTile>(e).is_some());
    }

    #[test]
    fn plugin_registers_loaders() {
        // Exercise the loaders through `load_from_bytes`: if either
        // loader is not registered, the handle finishes in `Failed`
        // state with a `NoLoaderRegistered` error.
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(TerrainPlugin);

        let server = app.world.resource::<AssetServer>();

        // Minimal valid `*.terrain` TOML covering both the header and
        // the (empty) layer list — exercises TerrainDataLoader.
        let toml = b"\
            [terrain]\n\
            grid_size = [1, 1]\n\
            tile_world_size = 256.0\n\
            height_range = [0.0, 10.0]\n\
            heightmap_resolution = 65\n\
            heightmap_format = \"R16Unorm\"\n\
            splatmap_resolution = 65\n";
        let handle = server.load_from_bytes::<crate::data::TerrainData>(AssetId::new(), toml);
        assert_eq!(
            handle.state(),
            acacia_loader::HandleState::Loaded,
            "TerrainDataLoader should accept the minimal valid TOML, got error: {:?}",
            handle.error()
        );

        // Empty tile blob is invalid input, but reaching
        // `AssetError::Deserialize` proves the loader was invoked
        // (vs. `AssetError::NoLoader`).
        let bad = server.load_from_bytes::<crate::data::TerrainTileData>(AssetId::new(), &[]);
        assert!(matches!(bad.state(), acacia_loader::HandleState::Failed));
        let err = bad.error().expect("loader returned an error");
        assert!(
            matches!(&*err, acacia_loader::error::AssetError::Deserialize(_)),
            "expected AssetError::Deserialize from TerrainTileDataLoader (proving the \
             loader was registered and invoked), got: {err:?}"
        );
    }

    #[cfg(feature = "runtime-render")]
    #[test]
    fn plugin_runs_without_camera_using_origin() {
        // No camera spawned => active_camera_world_position returns
        // None => streaming uses Vec3::ZERO. A single-tile terrain
        // centred away from the origin past load_distance should stay
        // Unloaded.
        let mut app = make_app();
        spawn_terrain(&mut app, UVec2::new(1, 1), 5_000.0);

        app.run_once();

        // Find the single tile child.
        let terrain_entity = find_terrain_entity(&app);
        let children = app.world.get_component::<Children>(terrain_entity).unwrap();
        assert_eq!(children.0.len(), 1);
        let tile = app
            .world
            .get_component::<TerrainTile>(children.0[0])
            .unwrap();
        // Tile centre is at (2500, 2500); distance from origin is
        // ~3535 > load_distance of 1000 -> still Unloaded.
        assert_eq!(tile.state, TileState::Unloaded);
    }

    #[cfg(feature = "runtime-render")]
    #[test]
    fn plugin_drives_2x2_grid_into_loading_state() {
        // Smoke-tests the plugin's schedule end to end: spawn a 2x2
        // terrain, place a camera at the grid centre, run one frame,
        // and assert every tile entered the load pipeline.
        //
        // Phase Gate calls for full promotion to `Active`, which
        // requires the upload system slice to consume the loaded
        // asset. The synthetic handle here never resolves, so tiles
        // sit at `Loading`; the corresponding `Active`-state test
        // arrives with the upload-system slice (see TerrainPlugin
        // module docs for the deferred dependency).
        let mut app = make_app();
        let tile_size = 256.0;
        spawn_terrain(&mut app, UVec2::new(2, 2), tile_size);
        // Camera at the centre of the 2x2 grid (4 tiles, total
        // 512x512, centre at (256, 256) on the XZ plane).
        spawn_camera(&mut app, Vec3::new(256.0, 0.0, 256.0), 0);

        app.run_once();

        let terrain_entity = find_terrain_entity(&app);
        let children = app.world.get_component::<Children>(terrain_entity).unwrap();
        assert_eq!(children.0.len(), 4, "spawn_tiles should create 4 children");

        // Every tile within load_distance has been pushed into the
        // load pipeline (Loading, since the synthetic handle never
        // resolves in this test harness).
        for child in children.0.iter().copied() {
            let tile = app.world.get_component::<TerrainTile>(child).unwrap();
            assert_eq!(
                tile.state,
                TileState::Loading,
                "tile {:?} should be Loading after one streaming tick",
                tile.coord
            );
            assert!(tile.tile_data.is_some());
        }
    }

    #[cfg(feature = "runtime-render")]
    #[test]
    fn plugin_picks_highest_priority_enabled_base_camera() {
        // Two cameras: a disabled high-priority one at (10000,0,10000)
        // and an enabled low-priority one at (0,0,0). The streaming
        // system should use the enabled camera's position.
        let mut app = make_app();
        spawn_terrain(&mut app, UVec2::new(1, 1), 256.0);
        spawn_camera(&mut app, Vec3::new(0.0, 0.0, 0.0), 0);

        // Disabled high-priority camera that, if used, would push the
        // tile far past unload_distance.
        let disabled = app.world.spawn();
        app.world.add_component(
            disabled,
            Camera3D {
                priority: 100,
                enabled: false,
                render_type: CameraRenderType::Base,
                ..Camera3D::default()
            },
        );
        app.world.add_component(
            disabled,
            GlobalTransform3D {
                position: Vec3::new(10_000.0, 0.0, 10_000.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        app.run_once();

        let terrain_entity = find_terrain_entity(&app);
        let children = app.world.get_component::<Children>(terrain_entity).unwrap();
        let tile = app
            .world
            .get_component::<TerrainTile>(children.0[0])
            .unwrap();
        assert_eq!(tile.state, TileState::Loading);
    }

    #[test]
    fn plugin_skips_loader_registration_without_asset_server() {
        // Embedder forgot AssetLoaderPlugin; TerrainPlugin should log
        // and continue (no panic). Component registration still
        // works, and the schedule must survive at least one tick
        // (streaming/collider sync are no-ops with no terrains and no
        // camera).
        let mut app = App::new();
        app.add_plugin(TerrainPlugin);
        // Registering hierarchy components so the schedule's exclusive
        // systems can borrow them if needed.
        app.world.register_component::<Children>("Children");
        app.world.register_component::<Parent>("Parent");
        let e = app.world.spawn();
        app.world
            .add_component(e, TerrainTile::unloaded(UVec2::new(0, 0)));
        assert!(app.world.get_component::<TerrainTile>(e).is_some());
        // Exercise the schedule end to end: the streaming and
        // collider-sync systems must not panic when the asset server
        // is absent.
        app.run_once();
    }

    #[cfg(feature = "runtime-render")]
    fn find_terrain_entity(app: &App) -> acacia_core::Entity {
        let tid = acacia_core::ComponentTypeId::of::<Terrain>();
        for table in app.world.archetypes().tables_iter() {
            if !table.has_component(tid) {
                continue;
            }
            if let Some(e) = table.entities().first().copied() {
                return e;
            }
        }
        panic!("no terrain entity in world");
    }
}
