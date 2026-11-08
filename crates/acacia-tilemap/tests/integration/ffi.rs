//! FFI-surface tests for the tilemap component.
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points exposed by `acacia_tilemap::ffi`, and clears the pointer on the
//! way out so other tests start clean. One further test holds the domain FFI
//! contract: the export table names every `#[unsafe(no_mangle)]` item this crate
//! declares.

use std::path::Path;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_loader::Handle;
use acacia_render2d::{Rect2, TextureAtlas};
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    take_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use acacia_tilemap::ffi::{
    DOMAIN_FFI_EXPORTS, acacia_tilemap_cell_has_collision, acacia_tilemap_get_cell_bounds,
    acacia_tilemap_get_projection, acacia_tilemap_get_tile, acacia_tilemap_set_tile,
    acacia_tilemap_tile_has_collision, acacia_tilemap_tile_to_world, acacia_tilemap_world_to_tile,
};
use acacia_tilemap::{Projection, RectInt, TileCell, TileCollision, TileDef, Tilemap2D, Tileset};
use glam::{IVec2, UVec2, Vec2};

mod bounds;
mod codec;
mod properties;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    let _ = take_commands();
}

fn cell_bounds(entity: FfiEntity) -> (i32, i32, i32, i32) {
    let (mut x, mut y, mut width, mut height) = (i32::MIN, i32::MIN, -1, -1);
    assert_eq!(
        unsafe { acacia_tilemap_get_cell_bounds(entity, &mut x, &mut y, &mut width, &mut height) },
        StatusCode::Ok
    );
    (x, y, width, height)
}

fn tile_at(entity: FfiEntity, x: i32, y: i32) -> i32 {
    let mut tile = i32::MIN;
    assert_eq!(
        unsafe { acacia_tilemap_get_tile(entity, x, y, &mut tile) },
        StatusCode::Ok
    );
    tile
}

fn loaded_tileset_handle(tile_size: UVec2, defs: Vec<TileDef>) -> Handle<Tileset> {
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    atlas.set_loading();
    atlas.set_loaded(TextureAtlas {
        width: 64,
        height: 64,
        ..Default::default()
    });
    let handle = Handle::<Tileset>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(Tileset {
        atlas,
        tile_size,
        tiles: defs,
    });
    handle
}

fn solid_def() -> TileDef {
    TileDef {
        sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision::Full),
        properties: Default::default(),
        animation: Vec::new(),
    }
}

fn open_def() -> TileDef {
    TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0)))
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> RectInt {
    RectInt::new(IVec2::new(x, y), IVec2::new(width, height))
}

/// Tilemap whose bounds start at cell `(0, 0)` and span `size`.
fn spawn_tilemap(tileset: Handle<Tileset>, size: UVec2, tiles: Vec<TileCell>) -> FfiEntity {
    spawn_tilemap_in(tileset, RectInt::new(IVec2::ZERO, size.as_ivec2()), tiles)
}

fn spawn_tilemap_in(tileset: Handle<Tileset>, bounds: RectInt, tiles: Vec<TileCell>) -> FfiEntity {
    let entity = acacia_entity_create();
    let tilemap = Tilemap2D::with_tiles(tileset, Handle::new(AssetId::new()), bounds, 0, 0, tiles)
        .expect("one cell per bounds cell");
    with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), tilemap));
    entity
}

#[test]
fn cell_bounds_and_projection_report_component_state() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap_in(tileset, rect(-1, 2, 3, 2), vec![TileCell::EMPTY; 6]);

        assert_eq!(cell_bounds(entity), (-1, 2, 3, 2));

        let mut projection = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap_get_projection(entity, &mut projection) },
            StatusCode::Ok
        );
        assert_eq!(projection, 0);

        with_world_mut(|w| {
            w.get_component_mut::<Tilemap2D>(acacia_core::Entity::from(entity))
                .expect("tilemap present")
                .set_projection(Projection::Isometric);
        });
        assert_eq!(
            unsafe { acacia_tilemap_get_projection(entity, &mut projection) },
            StatusCode::Ok
        );
        assert_eq!(projection, 1);
    })
    .expect("no world is bound");
}

#[test]
fn missing_component_reports_component_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::ComponentNotFound
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_tile_writes_and_get_tile_reads_immediately() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell::EMPTY; 4]);

        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, -1);

        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, 1), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, 1);

        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, -1), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, -1);

        // A cell outside the bounds reads empty.
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, -1, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, -1);

        // Unknown ids are rejected up front.
        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, -2),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_tile_requires_loaded_tileset_only_for_real_ids() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bare = Handle::<Tileset>::new(AssetId::new());
        let entity = spawn_tilemap(bare, UVec2::new(1, 1), vec![TileCell::new(0)]);

        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, 0),
            StatusCode::InvalidArgument
        );
        // Clearing needs no id validation, so it works without the asset.
        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, -1), StatusCode::Ok);

        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, -1);
    })
    .expect("no world is bound");
}

#[test]
fn collision_queries_read_the_tileset_defs() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(
            tileset,
            UVec2::new(2, 2),
            vec![
                TileCell::new(0),
                TileCell::new(1),
                TileCell::EMPTY,
                TileCell::EMPTY,
            ],
        );

        let mut has = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 0, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 1);
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 1, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 0, 1, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);
        // A cell outside the bounds holds no tile, so no collision.
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 5, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);

        assert_eq!(
            unsafe { acacia_tilemap_tile_has_collision(entity, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 1);
        assert_eq!(
            unsafe { acacia_tilemap_tile_has_collision(entity, 1, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);
        assert_eq!(
            unsafe { acacia_tilemap_tile_has_collision(entity, 5, &mut has) },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn world_round_trips_cells_in_both_projections() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(64, 32), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(4, 4), vec![TileCell::EMPTY; 16]);
        let e = acacia_core::Entity::from(entity);
        with_world_mut(|w| {
            let mut transform = GlobalTransform2D::identity();
            transform.position = Vec2::new(3.0, -1.5);
            w.add_component(e, transform);
        });

        for projection in [Projection::Orthogonal, Projection::Isometric] {
            with_world_mut(|w| {
                w.get_component_mut::<Tilemap2D>(e)
                    .expect("tilemap present")
                    .set_projection(projection);
            });
            for (cx, cy) in [(0, 0), (3, 1), (-2, 4)] {
                let mut centre = FfiVec2 { x: 0.0, y: 0.0 };
                assert_eq!(
                    unsafe { acacia_tilemap_tile_to_world(entity, cx, cy, &mut centre) },
                    StatusCode::Ok
                );
                let (mut out_x, mut out_y) = (i32::MIN, i32::MIN);
                assert_eq!(
                    unsafe { acacia_tilemap_world_to_tile(entity, centre, &mut out_x, &mut out_y) },
                    StatusCode::Ok
                );
                assert_eq!((out_x, out_y), (cx, cy), "{projection:?}");
            }
        }

        // Orthogonal origin is cell (0, 0)'s min corner: with 64x32 px tiles
        // at the default 100 ppu the centre of (0, 0) sits half a tile in.
        with_world_mut(|w| {
            w.get_component_mut::<Tilemap2D>(e)
                .expect("tilemap present")
                .set_projection(Projection::Orthogonal);
        });
        let mut centre = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_tilemap_tile_to_world(entity, 0, 0, &mut centre) },
            StatusCode::Ok
        );
        assert_eq!((centre.x, centre.y), (3.0 + 0.32, -1.5 + 0.16));
    })
    .expect("no world is bound");
}

#[test]
fn coordinate_conversion_requires_global_transform() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell::EMPTY]);

        let (mut out_x, mut out_y) = (0i32, 0i32);
        assert_eq!(
            unsafe {
                acacia_tilemap_world_to_tile(
                    entity,
                    FfiVec2 { x: 0.0, y: 0.0 },
                    &mut out_x,
                    &mut out_y,
                )
            },
            StatusCode::MissingRequiredComponent
        );
    })
    .expect("no world is bound");
}

#[test]
fn deferred_set_tile_overlays_reads_and_flushes() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell::new(1)]);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_tilemap_set_tile(entity, 0, 0, 0), StatusCode::Ok);

        // Bad writes are still rejected at call time in deferred mode: growth
        // past i32 and an id outside the tileset.
        assert_eq!(
            acacia_tilemap_set_tile(entity, i32::MAX, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap_set_tile(entity, 0, 0, 9),
            StatusCode::InvalidArgument
        );

        // The calling script reads its own pending write...
        let mut tile = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap_get_tile(entity, 0, 0, &mut tile) },
            StatusCode::Ok
        );
        assert_eq!(tile, 0);
        let mut has = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap_cell_has_collision(entity, 0, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 1);

        // ...while the live component is untouched until the flush.
        scope.with_mut(|world| {
            let live = world
                .get_component::<Tilemap2D>(e)
                .expect("tilemap present");
            assert_eq!(live.get_tile(IVec2::new(0, 0)), TileCell::new(1));
        });

        end_script_overlay();
        assert!(
            acacia_scripting_core::script_commands::overlay_get_tilemap_tile(e, 0, 0).is_none(),
            "overlay must be cleared after the script scope"
        );

        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let live = world
                .get_component::<Tilemap2D>(e)
                .expect("tilemap present");
            assert_eq!(live.get_tile(IVec2::new(0, 0)), TileCell::new(0));
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ffi");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the tilemap sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered tilemap FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "tilemap");
}
