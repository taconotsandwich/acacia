//! FFI-surface tests for the `Tilemap3D` component.
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points in `acacia_tilemap3d_ffi`, and clears the pointer
//! on the way out so other tests start clean. One further test holds the
//! `tilemap3d` domain FFI contract: the export table names every
//! `#[unsafe(no_mangle)]` item under `src`.

use acacia_core::{AssetId, BoundsInt, Vector3, Vector3Int};
use acacia_tilemap3d::engine::Tilemap3DHandles;
use std::path::Path;

use acacia_ecs::World;
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::{acacia_entity_create, acacia_entity_destroy};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use acacia_tilemap3d::{
    CellOrientation, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, Tilemap3D, Tileset3D,
};
use acacia_tilemap3d_ffi::{
    DOMAIN_FFI_EXPORTS, acacia_tilemap3d_box_fill, acacia_tilemap3d_clear_all_cells, acacia_tilemap3d_compress_bounds,
    acacia_tilemap3d_get_cell_bounds, acacia_tilemap3d_get_cell_size, acacia_tilemap3d_get_receive_shadows,
    acacia_tilemap3d_get_shadow_casting_mode, acacia_tilemap3d_get_tile, acacia_tilemap3d_get_used_cell_count,
    acacia_tilemap3d_get_used_cells, acacia_tilemap3d_get_used_cells_by_tile, acacia_tilemap3d_resize_bounds,
    acacia_tilemap3d_set_cell_size, acacia_tilemap3d_set_receive_shadows, acacia_tilemap3d_set_shadow_casting_mode,
    acacia_tilemap3d_set_tile,
};

use acacia_scripting_ffi::test_support::Slot;

mod auto_tile;
mod codec;
mod layout;
mod queries;
mod scene_tiles;
mod settings;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap3D>("Tilemap3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    let _ = take_commands();
}

fn tile_def(id: u32, collision: TileCollision3D) -> TileDef3D {
    TileDef3D {
        id,
        name: format!("tile {id}"),
        preview: AssetId::NIL,
        parts: Vec::new(),
        collision,
        navigation: TileNavigationSource3D::None,
        navigation_area: None,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        properties: Default::default(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

/// A loaded tileset of a solid tile 0 and an open tile 1.
fn loaded_tileset() -> Handle<Tileset3D> {
    loaded_tileset_of(vec![
        tile_def(0, TileCollision3D::Box(None)),
        tile_def(1, TileCollision3D::None),
    ])
}

fn loaded_tileset_of(tiles: Vec<TileDef3D>) -> Handle<Tileset3D> {
    let handle = Handle::<Tileset3D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_tilemap3d::engine::new_tileset_3d(tiles).expect("distinct tile ids"),
    );
    handle
}

fn spawn_tilemap(tileset: Handle<Tileset3D>, tiles: &[(Vector3Int, TileCell3D)]) -> FfiEntity {
    let entity = acacia_entity_create();
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset_handle(tileset);
    for &(cell, tile) in tiles {
        tilemap.set_tile(cell, tile).expect("representable bounds");
    }
    with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), tilemap));
    entity
}

fn add_transform(entity: FfiEntity, transform: WorldTransform3D) {
    with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), transform));
}

fn live<R>(world: &World, entity: FfiEntity, read: impl FnOnce(&Tilemap3D) -> R) -> R {
    let tilemap = world
        .get_component::<Tilemap3D>(acacia_core::Entity::from(entity))
        .expect("tilemap present");
    read(&tilemap)
}

fn orientation(index: u8) -> CellOrientation {
    CellOrientation::new(index).expect("an orientation below 24")
}

fn ffi(v: Vector3) -> FfiVec3 {
    FfiVec3 { x: v.x, y: v.y, z: v.z }
}

fn vec3(v: FfiVec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

fn tile_at(entity: FfiEntity, cell: Vector3Int) -> (i32, u8) {
    let (mut tile, mut turn) = (Slot::new(i32::MIN), Slot::new(u8::MAX));
    assert_eq!(
        acacia_tilemap3d_get_tile(entity, cell.x, cell.y, cell.z, tile.out(), turn.out()),
        StatusCode::Ok
    );
    (tile.get(), turn.get())
}

fn cell_bounds(entity: FfiEntity) -> BoundsInt {
    let mut out = Slot::new([i32::MIN; 6]);
    assert_eq!(acacia_tilemap3d_get_cell_bounds(entity, out.out()), StatusCode::Ok);
    let [x, y, z, width, height, depth] = out.get();
    BoundsInt::new(Vector3Int::new(x, y, z), Vector3Int::new(width, height, depth))
}

fn bounds(position: [i32; 3], size: [i32; 3]) -> BoundsInt {
    BoundsInt::new(Vector3Int::from_array(position), Vector3Int::from_array(size))
}

fn set_tile(entity: FfiEntity, cell: Vector3Int, tile_id: i32, turn: u8) -> StatusCode {
    acacia_tilemap3d_set_tile(entity, cell.x, cell.y, cell.z, tile_id, turn)
}

fn box_fill(entity: FfiEntity, area: BoundsInt, tile_id: i32, turn: u8) -> StatusCode {
    let (p, s) = (area.position(), area.size());
    acacia_tilemap3d_box_fill(entity, p.x, p.y, p.z, s.x, s.y, s.z, tile_id, turn)
}

fn resize_bounds(entity: FfiEntity, area: BoundsInt) -> StatusCode {
    let (p, s) = (area.position(), area.size());
    acacia_tilemap3d_resize_bounds(entity, p.x, p.y, p.z, s.x, s.y, s.z)
}

/// Calls the used-cell export for `tile_id`, or for every tile when it is
/// `None`, and returns the status and the count it reported.
///
/// # Safety
///
/// `out` must point to `capacity` writable x, y, z triples unless the
/// export refuses the buffer before writing it.
unsafe fn read_used_cells(
    entity: FfiEntity,
    tile_id: Option<i32>,
    out: *mut [i32; 3],
    capacity: i32,
) -> (StatusCode, i32) {
    let (out, mut count) = (out.cast::<i32>(), Slot::new(-1));
    // SAFETY: the caller upholds this function's contract.
    let status = unsafe {
        match tile_id {
            Some(id) => acacia_tilemap3d_get_used_cells_by_tile(entity, id, out, capacity, count.out()),
            None => acacia_tilemap3d_get_used_cells(entity, out, capacity, count.out()),
        }
    };
    (status, count.get())
}

/// The used cells, read the way the managed side does: probe the count,
/// then copy with room for exactly that many.
fn used_cells(entity: FfiEntity, tile_id: Option<i32>) -> Vec<Vector3Int> {
    // SAFETY: a zero capacity probes the count, so the null buffer is never
    // written.
    let (status, count) = unsafe { read_used_cells(entity, tile_id, std::ptr::null_mut(), 0) };
    assert_eq!(status, StatusCode::Ok);
    let len = usize::try_from(count).expect("the used cell count is not negative");
    let mut out = vec![[i32::MIN; 3]; len];
    // SAFETY: `out` holds `count` writable triples.
    let copied = unsafe { read_used_cells(entity, tile_id, out.as_mut_ptr(), count) };
    assert_eq!(copied, (StatusCode::Ok, count));
    let mut cells: Vec<Vector3Int> = out.into_iter().map(Vector3Int::from_array).collect();
    cells.sort_by_key(|c| (c.x, c.y, c.z));
    cells
}

#[test]
fn ffi_set_tile_grows_cell_bounds() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        assert_eq!(cell_bounds(entity), BoundsInt::default());

        assert_eq!(set_tile(entity, Vector3Int::new(2, -1, 5), 0, 0), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), bounds([2, -1, 5], [1, 1, 1]));
        assert_eq!(set_tile(entity, Vector3Int::new(-1, 1, 0), 1, 0), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), bounds([-1, -1, 0], [4, 3, 6]));

        // Clearing a cell outside the bounds leaves them alone.
        assert_eq!(set_tile(entity, Vector3Int::new(40, 0, 0), -1, 0), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), bounds([-1, -1, 0], [4, 3, 6]));

        // A tile the bounds cannot grow to hold is refused, not wrapped.
        assert_eq!(
            set_tile(entity, Vector3Int::new(i32::MAX, 0, 0), 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(cell_bounds(entity), bounds([-1, -1, 0], [4, 3, 6]));
    })
    .expect("no world is bound");
}

#[test]
fn ffi_set_tile_then_get_tile_returns_tile_and_orientation() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let cell = Vector3Int::new(3, 0, -2);
        assert_eq!(tile_at(entity, cell), (-1, 0));

        assert_eq!(set_tile(entity, cell, 1, 17), StatusCode::Ok);
        assert_eq!(tile_at(entity, cell), (1, 17));
        scope.with_mut(|world| {
            assert_eq!(
                live(world, entity, |t| t.get_tile(cell)),
                TileCell3D::new(1, orientation(17))
            );
        });

        // An empty cell reads orientation 0 whatever was cleared from it, and
        // every cell outside the bounds reads empty.
        assert_eq!(set_tile(entity, cell, -1, 9), StatusCode::Ok);
        assert_eq!(tile_at(entity, cell), (-1, 0));
        assert_eq!(tile_at(entity, Vector3Int::new(-50, 50, 50)), (-1, 0));
    })
    .expect("no world is bound");
}

#[test]
fn ffi_cell_writes_reject_bad_ids_orientations_and_pointers() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let cell = Vector3Int::ZERO;
        let entity = spawn_tilemap(loaded_tileset(), &[(cell, TileCell3D::new(1, orientation(2)))]);

        assert_eq!(set_tile(entity, cell, 2, 0), StatusCode::InvalidArgument);
        assert_eq!(set_tile(entity, cell, -2, 0), StatusCode::InvalidArgument);
        assert_eq!(set_tile(entity, cell, 0, 24), StatusCode::InvalidArgument);
        assert_eq!(set_tile(entity, cell, -1, 24), StatusCode::InvalidArgument);
        let area = bounds([0, 0, 0], [2, 2, 2]);
        assert_eq!(box_fill(entity, area, 2, 0), StatusCode::InvalidArgument);
        assert_eq!(box_fill(entity, area, 0, 30), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_tilemap3d_box_fill(entity, 0, 0, 0, 1, -1, 1, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap3d_resize_bounds(entity, i32::MAX, 0, 0, 2, 1, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(tile_at(entity, cell), (1, 2));

        let mut turn = Slot::new(0u8);
        assert_eq!(
            acacia_tilemap3d_get_tile(entity, 0, 0, 0, Out::null(), turn.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_tile: null pointer");
        assert_eq!(
            acacia_tilemap3d_get_cell_bounds(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_bounds: null pointer");
        assert_eq!(
            acacia_tilemap3d_get_used_cell_count(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_count: null pointer");

        // SAFETY: a null buffer with a nonzero capacity is refused before it
        // is written.
        let (status, _) = unsafe { read_used_cells(entity, None, std::ptr::null_mut(), 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_cells: null pointer with length 1");
        let mut out = [[0i32; 3]; 1];
        // SAFETY: a negative capacity is refused before `out` is written.
        let (status, _) = unsafe { read_used_cells(entity, Some(0), out.as_mut_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_cells: negative length -1");
        // SAFETY: the capacity is zero, so the null buffer is never written.
        let (status, _) = unsafe { read_used_cells(entity, Some(-1), std::ptr::null_mut(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "tile id -1 is not an index");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_missing_component_and_dead_entity_report_their_status() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bare = acacia_entity_create();
        let (mut tile, mut turn) = (Slot::new(0i32), Slot::new(0u8));
        assert_eq!(
            acacia_tilemap3d_get_tile(bare, 0, 0, 0, tile.out(), turn.out()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(set_tile(bare, Vector3Int::ZERO, -1, 0), StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_tilemap3d_set_shadow_casting_mode(bare, 1),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_tilemap3d_set_receive_shadows(bare, 1),
            StatusCode::ComponentNotFound
        );

        let entity = spawn_tilemap(loaded_tileset(), &[]);
        assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);
        assert_eq!(
            acacia_tilemap3d_get_tile(entity, 0, 0, 0, tile.out(), turn.out()),
            StatusCode::EntityDead
        );
        assert_eq!(acacia_tilemap3d_clear_all_cells(entity), StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_set_tile_requires_a_loaded_tileset_only_for_real_ids() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bare = Handle::<Tileset3D>::new(AssetId::new());
        let cell = Vector3Int::new(1, 1, 1);
        let entity = spawn_tilemap(bare, &[(cell, TileCell3D::new(0, CellOrientation::IDENTITY))]);

        assert_eq!(set_tile(entity, cell, 0, 0), StatusCode::InvalidArgument);
        assert_eq!(
            box_fill(entity, bounds([0, 0, 0], [1, 1, 1]), 0, 0),
            StatusCode::InvalidArgument
        );
        // Clearing needs no id validation, so it works without the asset.
        assert_eq!(set_tile(entity, cell, -1, 0), StatusCode::Ok);
        assert_eq!(tile_at(entity, cell), (-1, 0));
    })
    .expect("no world is bound");
}

#[test]
fn ffi_box_fill_and_used_cells_cover_the_box() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let area = bounds([0, 0, 0], [2, 1, 3]);
        assert_eq!(box_fill(entity, area, 0, 4), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), area);
        assert_eq!(tile_at(entity, Vector3Int::new(1, 0, 2)), (0, 4));

        let mut count = Slot::new(-1);
        assert_eq!(
            acacia_tilemap3d_get_used_cell_count(entity, count.out()),
            StatusCode::Ok
        );
        assert_eq!(count.get(), 6);
        let mut every: Vec<Vector3Int> = area.cells().collect();
        every.sort_by_key(|c| (c.x, c.y, c.z));
        assert_eq!(used_cells(entity, None), every);

        // A short buffer receives the count only.
        let mut out = [[i32::MIN; 3]; 1];
        // SAFETY: `out` holds one writable triple.
        let short = unsafe { read_used_cells(entity, None, out.as_mut_ptr(), 1) };
        assert_eq!((short, out), ((StatusCode::Ok, 6), [[i32::MIN; 3]]));

        assert_eq!(set_tile(entity, Vector3Int::new(0, 0, 1), 1, 0), StatusCode::Ok);
        assert_eq!(used_cells(entity, Some(1)), vec![Vector3Int::new(0, 0, 1)]);
        assert_eq!(used_cells(entity, Some(0)).len(), 5);
        assert!(used_cells(entity, Some(7)).is_empty());

        // Filling with -1 clears the box; the bounds stay.
        assert_eq!(box_fill(entity, bounds([0, 0, 0], [2, 1, 2]), -1, 0), StatusCode::Ok);
        assert_eq!(
            used_cells(entity, None),
            vec![Vector3Int::new(0, 0, 2), Vector3Int::new(1, 0, 2)]
        );
        assert_eq!(cell_bounds(entity), area);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_clear_resize_and_compress_bounds() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let one = TileCell3D::new(1, CellOrientation::IDENTITY);
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[(Vector3Int::ZERO, one), (Vector3Int::new(3, 2, 1), one)],
        );
        assert_eq!(cell_bounds(entity), bounds([0, 0, 0], [4, 3, 2]));

        assert_eq!(resize_bounds(entity, bounds([1, 1, 1], [4, 4, 4])), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), bounds([1, 1, 1], [4, 4, 4]));
        assert_eq!(tile_at(entity, Vector3Int::ZERO), (-1, 0));
        assert_eq!(tile_at(entity, Vector3Int::new(3, 2, 1)), (1, 0));

        assert_eq!(acacia_tilemap3d_compress_bounds(entity), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), bounds([3, 2, 1], [1, 1, 1]));

        assert_eq!(acacia_tilemap3d_clear_all_cells(entity), StatusCode::Ok);
        assert!(used_cells(entity, None).is_empty());
        assert_eq!(cell_bounds(entity), bounds([3, 2, 1], [1, 1, 1]));
        assert_eq!(acacia_tilemap3d_compress_bounds(entity), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), BoundsInt::default());
    })
    .expect("no world is bound");
}

#[test]
fn ffi_deferred_edits_read_through_then_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let one = TileCell3D::new(1, CellOrientation::IDENTITY);
        let entity = spawn_tilemap(loaded_tileset(), &[(Vector3Int::ZERO, one)]);
        let next = Vector3Int::new(1, 0, 0);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(set_tile(entity, Vector3Int::ZERO, 0, 5), StatusCode::Ok);
        assert_eq!(tile_at(entity, Vector3Int::ZERO), (0, 5));
        assert_eq!(box_fill(entity, bounds([0, 0, 0], [2, 1, 1]), 1, 0), StatusCode::Ok);
        assert_eq!(tile_at(entity, Vector3Int::ZERO), (1, 0));
        assert_eq!(tile_at(entity, next), (1, 0));
        assert_eq!(acacia_tilemap3d_clear_all_cells(entity), StatusCode::Ok);
        assert_eq!(tile_at(entity, Vector3Int::ZERO), (-1, 0));
        assert_eq!(set_tile(entity, next, 0, 3), StatusCode::Ok);
        assert_eq!(tile_at(entity, next), (0, 3));
        assert_eq!(resize_bounds(entity, bounds([1, 0, 0], [1, 1, 1])), StatusCode::Ok);
        assert_eq!(tile_at(entity, next), (0, 3));
        assert_eq!(tile_at(entity, Vector3Int::ZERO), (-1, 0));
        assert_eq!(acacia_tilemap3d_compress_bounds(entity), StatusCode::Ok);

        let size = Vector3::splat(2.0);
        assert_eq!(acacia_tilemap3d_set_cell_size(entity, ffi(size)), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_set_shadow_casting_mode(entity, 2), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_set_receive_shadows(entity, 0), StatusCode::Ok);
        let mut out = Slot::new(ffi(Vector3::splat(f32::NAN)));
        assert_eq!(acacia_tilemap3d_get_cell_size(entity, out.out()), StatusCode::Ok);
        assert_eq!(vec3(out.get()), size);
        let mut mode = Slot::new(u8::MAX);
        assert_eq!(
            acacia_tilemap3d_get_shadow_casting_mode(entity, mode.out()),
            StatusCode::Ok
        );
        assert_eq!(mode.get(), 2);
        let mut receive = Slot::new(u8::MAX);
        assert_eq!(
            acacia_tilemap3d_get_receive_shadows(entity, receive.out()),
            StatusCode::Ok
        );
        assert_eq!(receive.get(), 0);

        // Bad writes are still refused at call time.
        assert_eq!(set_tile(entity, next, 9, 0), StatusCode::InvalidArgument);
        assert_eq!(
            set_tile(entity, Vector3Int::new(i32::MAX, 0, 0), 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap3d_set_cell_size(entity, ffi(Vector3::ZERO)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap3d_set_shadow_casting_mode(entity, 9),
            StatusCode::InvalidArgument
        );

        // Bounds and the live component stay committed until the flush.
        assert_eq!(cell_bounds(entity), bounds([0, 0, 0], [1, 1, 1]));
        scope.with_mut(|world| {
            live(world, entity, |t| {
                assert_eq!(t.get_tile(Vector3Int::ZERO), one);
                assert_eq!(t.cell_size(), Vector3::ONE);
                assert_eq!(t.shadow_casting_mode(), acacia_core::ShadowCastingMode::On);
                assert!(t.receive_shadows());
            });
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(tile_at(entity, next), (0, 3));
        scope.with_mut(|world| {
            live(world, entity, |t| {
                assert_eq!(t.get_tile(Vector3Int::ZERO), TileCell3D::EMPTY);
                assert_eq!(t.get_tile(next), TileCell3D::new(0, orientation(3)));
                assert_eq!(t.cell_bounds(), bounds([1, 0, 0], [1, 1, 1]));
                assert_eq!(t.used_cell_count(), 1);
                assert_eq!(t.cell_size(), size);
                assert_eq!(t.shadow_casting_mode(), acacia_core::ShadowCastingMode::TwoSided);
                assert!(!t.receive_shadows());
            });
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn ffi_domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered =
        unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS).expect("the tilemap3d sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered tilemap3d FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "tilemap3d");
}
