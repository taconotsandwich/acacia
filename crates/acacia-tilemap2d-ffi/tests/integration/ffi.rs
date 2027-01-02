//! FFI-surface tests for the tilemap component.
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points exposed by `acacia_tilemap2d_ffi`, and clears the pointer on the
//! way out so other tests start clean. One further test holds the domain FFI
//! contract: the export table names every `#[unsafe(no_mangle)]` item this crate
//! declares.

use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Rect, RectInt, Vector2, Vector2Int};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use std::path::Path;

use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use acacia_tilemap::{TileCell2D, TileCollision2D, TileData2D, TileDef2D, Tilemap2D, TilemapProjection, Tileset2D};
use acacia_tilemap2d_ffi::{
    DOMAIN_FFI_EXPORTS, acacia_tilemap2d_cell_has_collision, acacia_tilemap2d_get_cell_bounds,
    acacia_tilemap2d_get_projection, acacia_tilemap2d_get_tile, acacia_tilemap2d_set_tile,
    acacia_tilemap2d_tile_has_collision, acacia_tilemap2d_tile_to_world, acacia_tilemap2d_world_to_tile,
};
use glam::{IVec2, UVec2, Vec2};

use acacia_scripting_ffi::test_support::Slot;

mod auto_tile;
mod bounds;
mod codec;
mod layout;
mod navigation;
mod properties;
mod scene_tiles;
mod tint;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    let _ = take_commands();
}

fn cell_bounds(entity: FfiEntity) -> (i32, i32, i32, i32) {
    let [mut x, mut y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
    let [mut width, mut height] = [Slot::new(-1), Slot::new(-1)];
    assert_eq!(
        acacia_tilemap2d_get_cell_bounds(entity, x.out(), y.out(), width.out(), height.out()),
        StatusCode::Ok
    );
    (x.get(), y.get(), width.get(), height.get())
}

/// The cell value at `(x, y)`: its tile id, flip bits and tint.
fn tinted_cell_at(entity: FfiEntity, x: i32, y: i32) -> (i32, u8, u8) {
    let mut tile = Slot::new(i32::MIN);
    let mut flips = Slot::new(u8::MAX);
    let mut tint = Slot::new(u8::MAX);
    assert_eq!(
        acacia_tilemap2d_get_tile(entity, x, y, tile.out(), flips.out(), tint.out()),
        StatusCode::Ok
    );
    (tile.get(), flips.get(), tint.get())
}

/// The cell value at `(x, y)`, of an untinted cell: its tile id and flip bits.
fn cell_at(entity: FfiEntity, x: i32, y: i32) -> (i32, u8) {
    let (tile, flips, tint) = tinted_cell_at(entity, x, y);
    assert_eq!(tint, 0, "cell ({x}, {y}) holds tile {tile} tinted");
    (tile, flips)
}

/// The tile id at `(x, y)`, of a cell with no flips.
fn tile_at(entity: FfiEntity, x: i32, y: i32) -> i32 {
    let (tile, flips) = cell_at(entity, x, y);
    assert_eq!(flips, 0, "cell ({x}, {y}) holds tile {tile} flipped");
    tile
}

fn has_collision(call: impl FnOnce(Out<'_, u8>) -> StatusCode) -> Result<u8, StatusCode> {
    let mut has = Slot::new(u8::MAX);
    match call(has.out()) {
        StatusCode::Ok => Ok(has.get()),
        status => Err(status),
    }
}

fn loaded_tileset_handle(tile_size: UVec2, defs: Vec<TileDef2D>) -> Handle<Tileset2D> {
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 64,
            height: 64,
            ..Default::default()
        }),
    );
    let handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(atlas, tile_size, defs),
    );
    handle
}

fn solid_def() -> TileDef2D {
    TileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision2D::Full),
        navigation: None,
        occluder: None,
        properties: Default::default(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

fn open_def() -> TileDef2D {
    TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)))
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(width, height))
}

/// Tilemap whose bounds start at cell `(0, 0)` and span `size`.
fn spawn_tilemap(tileset: Handle<Tileset2D>, size: UVec2, tiles: Vec<TileCell2D>) -> FfiEntity {
    spawn_tilemap_in(
        tileset,
        RectInt::new(Vector2Int::ZERO, size.as_ivec2().to_script()),
        tiles,
    )
}

fn spawn_tilemap_in(tileset: Handle<Tileset2D>, bounds: RectInt, tiles: Vec<TileCell2D>) -> FfiEntity {
    let entity = acacia_entity_create();
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(bounds, tiles).expect("one cell per bounds cell"));
    with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), tilemap));
    entity
}

#[test]
fn cell_bounds_and_projection_report_component_state() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap_in(tileset, rect(-1, 2, 3, 2), vec![TileCell2D::EMPTY; 6]);

        assert_eq!(cell_bounds(entity), (-1, 2, 3, 2));

        let mut projection = Slot::new(u8::MAX);
        assert_eq!(
            acacia_tilemap2d_get_projection(entity, projection.out()),
            StatusCode::Ok
        );
        assert_eq!(projection.get(), 0);

        with_world_mut(|w| {
            w.get_component_mut::<Tilemap2D>(acacia_core::Entity::from(entity))
                .expect("tilemap present")
                .set_projection(TilemapProjection::Isometric);
        });
        assert_eq!(
            acacia_tilemap2d_get_projection(entity, projection.out()),
            StatusCode::Ok
        );
        assert_eq!(projection.get(), 1);
    })
    .expect("no world is bound");
}

#[test]
fn missing_component_reports_component_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut tile = Slot::new(0i32);
        let mut flips = Slot::new(0u8);
        let mut tint = Slot::new(0u8);
        assert_eq!(
            acacia_tilemap2d_get_tile(entity, 0, 0, tile.out(), flips.out(), tint.out()),
            StatusCode::ComponentNotFound
        );
    })
    .expect("no world is bound");
}

#[test]
fn get_tile_names_the_missing_output() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell2D::EMPTY]);
        let mut tile = Slot::new(0i32);
        let mut flips = Slot::new(0u8);
        let mut tint = Slot::new(0u8);
        assert_eq!(
            acacia_tilemap2d_get_tile(entity, 0, 0, Out::null(), flips.out(), tint.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_tile: null pointer");
        assert_eq!(
            acacia_tilemap2d_get_tile(entity, 0, 0, tile.out(), Out::null(), tint.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_flips: null pointer");
        assert_eq!(
            acacia_tilemap2d_get_tile(entity, 0, 0, tile.out(), flips.out(), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_tint: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn set_tile_keeps_each_flip_and_get_tile_reads_them() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(4, 1), vec![TileCell2D::EMPTY; 4]);
        let e = acacia_core::Entity::from(entity);

        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, 1, 1, 0), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tile(entity, 1, 0, 0, 2, 0), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tile(entity, 2, 0, 1, 4, 0), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tile(entity, 3, 0, 0, 7, 0), StatusCode::Ok);
        assert_eq!(cell_at(entity, 0, 0), (1, 1));
        assert_eq!(cell_at(entity, 1, 0), (0, 2));
        assert_eq!(cell_at(entity, 2, 0), (1, 4));
        assert_eq!(cell_at(entity, 3, 0), (0, 7));

        scope.with_mut(|world| {
            let live = world.get_component::<Tilemap2D>(e).expect("tilemap present");
            assert_eq!(
                live.get_tile(Vector2Int::new(0, 0)),
                TileCell2D::transformed(1, true, false, false)
            );
            assert_eq!(
                live.get_tile(Vector2Int::new(1, 0)),
                TileCell2D::transformed(0, false, true, false)
            );
            assert_eq!(
                live.get_tile(Vector2Int::new(2, 0)),
                TileCell2D::transformed(1, false, false, true)
            );
            assert_eq!(
                live.get_tile(Vector2Int::new(3, 0)),
                TileCell2D::transformed(0, true, true, true)
            );
        });

        // Bits past the three flips, and flips on a clear, are refused.
        assert_eq!(
            acacia_tilemap2d_set_tile(entity, 0, 0, 1, 8, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "flips 0x08 set bits past the three flips");
        assert_eq!(
            acacia_tilemap2d_set_tile(entity, 0, 0, -1, 1, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "an empty cell has no flips");
        assert_eq!(cell_at(entity, 0, 0), (1, 1));

        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, -1, 0, 0), StatusCode::Ok);
        assert_eq!(cell_at(entity, 0, 0), (-1, 0));
    })
    .expect("no world is bound");
}

#[test]
fn set_tile_writes_and_get_tile_reads_immediately() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell2D::EMPTY; 4]);

        assert_eq!(tile_at(entity, 0, 0), -1);

        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, 1, 0, 0), StatusCode::Ok);
        assert_eq!(tile_at(entity, 0, 0), 1);

        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, -1, 0, 0), StatusCode::Ok);
        assert_eq!(tile_at(entity, 0, 0), -1);

        // A cell outside the bounds reads empty.
        assert_eq!(tile_at(entity, -1, 0), -1);

        // Unknown ids are rejected up front.
        assert_eq!(
            acacia_tilemap2d_set_tile(entity, 0, 0, 2, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap2d_set_tile(entity, 0, 0, -2, 0, 0),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_tile_requires_loaded_tileset_only_for_real_ids() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bare = Handle::<Tileset2D>::new(AssetId::new());
        let entity = spawn_tilemap(bare, UVec2::new(1, 1), vec![TileCell2D::new(0)]);

        assert_eq!(
            acacia_tilemap2d_set_tile(entity, 0, 0, 0, 0, 0),
            StatusCode::InvalidArgument
        );
        // Clearing needs no id validation, so it works without the asset.
        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, -1, 0, 0), StatusCode::Ok);

        assert_eq!(tile_at(entity, 0, 0), -1);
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
                TileCell2D::new(0),
                TileCell2D::new(1),
                TileCell2D::EMPTY,
                TileCell2D::EMPTY,
            ],
        );

        assert_eq!(
            has_collision(|out| acacia_tilemap2d_cell_has_collision(entity, 0, 0, out)),
            Ok(1)
        );
        assert_eq!(
            has_collision(|out| acacia_tilemap2d_cell_has_collision(entity, 1, 0, out)),
            Ok(0)
        );
        assert_eq!(
            has_collision(|out| acacia_tilemap2d_cell_has_collision(entity, 0, 1, out)),
            Ok(0)
        );
        // A cell outside the bounds holds no tile, so no collision.
        assert_eq!(
            has_collision(|out| acacia_tilemap2d_cell_has_collision(entity, 5, 0, out)),
            Ok(0)
        );

        assert_eq!(
            has_collision(|out| acacia_tilemap2d_tile_has_collision(entity, 0, out)),
            Ok(1)
        );
        assert_eq!(
            has_collision(|out| acacia_tilemap2d_tile_has_collision(entity, 1, out)),
            Ok(0)
        );
        assert_eq!(
            has_collision(|out| acacia_tilemap2d_tile_has_collision(entity, 5, out)),
            Err(StatusCode::InvalidArgument)
        );
    })
    .expect("no world is bound");
}

#[test]
fn world_round_trips_cells_in_both_projections() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(64, 32), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(4, 4), vec![TileCell2D::EMPTY; 16]);
        let e = acacia_core::Entity::from(entity);
        with_world_mut(|w| {
            let transform = acacia_ecs::engine::world_transform_2d(Vec2::new(3.0, -1.5), 0.0, Vec2::ONE);
            w.add_component(e, transform);
        });

        for projection in [TilemapProjection::Orthogonal, TilemapProjection::Isometric] {
            with_world_mut(|w| {
                w.get_component_mut::<Tilemap2D>(e)
                    .expect("tilemap present")
                    .set_projection(projection);
            });
            for (cx, cy) in [(0, 0), (3, 1), (-2, 4)] {
                let mut centre = Slot::new(FfiVec2 { x: 0.0, y: 0.0 });
                assert_eq!(
                    acacia_tilemap2d_tile_to_world(entity, cx, cy, centre.out()),
                    StatusCode::Ok
                );
                let [mut out_x, mut out_y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
                assert_eq!(
                    acacia_tilemap2d_world_to_tile(entity, centre.get(), out_x.out(), out_y.out()),
                    StatusCode::Ok
                );
                assert_eq!((out_x.get(), out_y.get()), (cx, cy), "{projection:?}");
            }
        }

        // Orthogonal origin is cell (0, 0)'s min corner: with 64x32 px tiles
        // at the default 100 ppu the centre of (0, 0) sits half a tile in.
        with_world_mut(|w| {
            w.get_component_mut::<Tilemap2D>(e)
                .expect("tilemap present")
                .set_projection(TilemapProjection::Orthogonal);
        });
        let mut centre = Slot::new(FfiVec2 { x: 0.0, y: 0.0 });
        assert_eq!(
            acacia_tilemap2d_tile_to_world(entity, 0, 0, centre.out()),
            StatusCode::Ok
        );
        let centre = centre.get();
        assert_eq!((centre.x, centre.y), (3.0 + 0.32, -1.5 + 0.16));
    })
    .expect("no world is bound");
}

#[test]
fn coordinate_conversion_requires_global_transform() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell2D::EMPTY]);

        let [mut out_x, mut out_y] = [Slot::new(0i32), Slot::new(0i32)];
        assert_eq!(
            acacia_tilemap2d_world_to_tile(entity, FfiVec2 { x: 0.0, y: 0.0 }, out_x.out(), out_y.out(),),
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
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell2D::new(1)]);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, 0, 6, 0), StatusCode::Ok);

        // Bad writes are still rejected at call time in deferred mode: growth
        // past i32 and an id outside the tileset.
        assert_eq!(
            acacia_tilemap2d_set_tile(entity, i32::MAX, 0, 0, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap2d_set_tile(entity, 0, 0, 9, 0, 0),
            StatusCode::InvalidArgument
        );

        // The calling script reads its own pending write...
        assert_eq!(cell_at(entity, 0, 0), (0, 6));
        assert_eq!(
            has_collision(|out| acacia_tilemap2d_cell_has_collision(entity, 0, 0, out)),
            Ok(1)
        );

        // ...while the live component is untouched until the flush.
        scope.with_mut(|world| {
            let live = world.get_component::<Tilemap2D>(e).expect("tilemap present");
            assert_eq!(live.get_tile(Vector2Int::new(0, 0)), TileCell2D::new(1));
        });

        end_script_overlay();
        assert!(
            acacia_tilemap2d_ffi::overlays::overlay_get_tilemap_tile(e, 0, 0).is_none(),
            "overlay must be cleared after the script scope"
        );

        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let live = world.get_component::<Tilemap2D>(e).expect("tilemap present");
            assert_eq!(
                live.get_tile(Vector2Int::new(0, 0)),
                TileCell2D::transformed(0, false, true, true)
            );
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
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered =
        unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS).expect("the tilemap sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered tilemap FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "tilemap");
}

/// A tilemap whose parent moved since propagation converts cells from where
/// the parent is now.
#[test]
fn world_coordinates_follow_a_parent_moved_since_propagation() {
    use acacia_ecs::{Children, Parent, Transform2D};

    let mut world = setup_world();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let at = |x, y| Transform2D::identity().with_local_position(Vector2::new(x, y));
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(100, 100), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(4, 4), vec![TileCell2D::EMPTY; 16]);
        with_world_mut(|w| {
            let parent = w.spawn();
            w.add_component(parent, at(1.0, 0.0));
            w.add_component(entity.into(), at(0.0, 2.0));
            w.set_parent(entity.into(), parent);
            w.propagate_transforms_2d();
            *w.get_component_mut::<Transform2D>(parent).expect("transform present") = at(8.0, 0.0);
        });

        let mut centre = Slot::new(FfiVec2 { x: 0.0, y: 0.0 });
        assert_eq!(
            acacia_tilemap2d_tile_to_world(entity, 0, 0, centre.out()),
            StatusCode::Ok
        );
        assert_eq!((centre.get().x, centre.get().y), (8.5, 2.5));
        let [mut x, mut y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
        assert_eq!(
            acacia_tilemap2d_world_to_tile(entity, FfiVec2 { x: 9.5, y: 4.5 }, x.out(), y.out()),
            StatusCode::Ok
        );
        assert_eq!((x.get(), y.get()), (1, 2));
    })
    .expect("no world is bound");
}
