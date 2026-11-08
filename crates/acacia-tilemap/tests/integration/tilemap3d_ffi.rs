//! FFI-surface tests for the `Tilemap3D` component.
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points in `acacia_tilemap::tilemap3d::ffi`, and clears the pointer
//! on the way out so other tests start clean. One further test holds the
//! `tilemap3d` domain FFI contract: the export table names every
//! `#[unsafe(no_mangle)]` item under `src/tilemap3d`.

use std::path::Path;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_ecs::transform3d::GlobalTransform3D;
use acacia_loader::Handle;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::{acacia_entity_create, acacia_entity_destroy};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    take_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use acacia_tilemap::BoundsInt;
use acacia_tilemap::tilemap3d::ffi::{
    DOMAIN_FFI_EXPORTS, acacia_tilemap3d_box_fill, acacia_tilemap3d_clear_all_cells,
    acacia_tilemap3d_compress_bounds, acacia_tilemap3d_get_cast_shadows,
    acacia_tilemap3d_get_cell_bounds, acacia_tilemap3d_get_cell_size, acacia_tilemap3d_get_tile,
    acacia_tilemap3d_get_used_cell_count, acacia_tilemap3d_get_used_cells,
    acacia_tilemap3d_get_used_cells_by_tile, acacia_tilemap3d_resize_bounds,
    acacia_tilemap3d_set_cast_shadows, acacia_tilemap3d_set_cell_size, acacia_tilemap3d_set_tile,
};
use acacia_tilemap::tilemap3d::{
    CellOrientation, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource, Tilemap3D,
    Tileset3D,
};
use glam::{IVec3, Vec3};

mod codec;
mod queries;
mod settings;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap3D>("Tilemap3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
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
        navigation: TileNavigationSource::None,
        navigation_area: None,
        cast_shadows: true,
        properties: Default::default(),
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
    handle.set_loading();
    handle.set_loaded(Tileset3D::new(tiles).expect("distinct tile ids"));
    handle
}

fn spawn_tilemap(tileset: Handle<Tileset3D>, tiles: &[(IVec3, TileCell3D)]) -> FfiEntity {
    let entity = acacia_entity_create();
    let mut tilemap = Tilemap3D::new();
    tilemap.set_tileset(tileset);
    for &(cell, tile) in tiles {
        tilemap.set_tile(cell, tile).expect("representable bounds");
    }
    with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), tilemap));
    entity
}

fn add_transform(entity: FfiEntity, transform: GlobalTransform3D) {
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

fn ffi(v: Vec3) -> FfiVec3 {
    FfiVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

fn vec3(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn tile_at(entity: FfiEntity, cell: IVec3) -> (i32, u8) {
    let (mut tile, mut turn) = (i32::MIN, u8::MAX);
    assert_eq!(
        unsafe { acacia_tilemap3d_get_tile(entity, cell.x, cell.y, cell.z, &mut tile, &mut turn) },
        StatusCode::Ok
    );
    (tile, turn)
}

fn cell_bounds(entity: FfiEntity) -> BoundsInt {
    let mut out = [i32::MIN; 6];
    assert_eq!(
        unsafe { acacia_tilemap3d_get_cell_bounds(entity, out.as_mut_ptr()) },
        StatusCode::Ok
    );
    BoundsInt::new(
        IVec3::new(out[0], out[1], out[2]),
        IVec3::new(out[3], out[4], out[5]),
    )
}

fn bounds(position: [i32; 3], size: [i32; 3]) -> BoundsInt {
    BoundsInt::new(IVec3::from_array(position), IVec3::from_array(size))
}

fn set_tile(entity: FfiEntity, cell: IVec3, tile_id: i32, turn: u8) -> StatusCode {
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

/// The used cells, read the way the managed side does: probe the count,
/// then copy with room for exactly that many.
fn used_cells(entity: FfiEntity, tile_id: Option<i32>) -> Vec<IVec3> {
    let read = |out: *mut i32, capacity: i32, count: &mut i32| unsafe {
        match tile_id {
            Some(id) => acacia_tilemap3d_get_used_cells_by_tile(entity, id, out, capacity, count),
            None => acacia_tilemap3d_get_used_cells(entity, out, capacity, count),
        }
    };
    let mut count = -1;
    assert_eq!(read(std::ptr::null_mut(), 0, &mut count), StatusCode::Ok);
    let mut out = vec![i32::MIN; count as usize * 3];
    let mut copied = -1;
    assert_eq!(read(out.as_mut_ptr(), count, &mut copied), StatusCode::Ok);
    assert_eq!(copied, count);
    let mut cells: Vec<IVec3> = out
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[x, y, z]| IVec3::new(x, y, z))
        .collect();
    cells.sort_by_key(|c| (c.x, c.y, c.z));
    cells
}

#[test]
fn ffi_set_tile_grows_cell_bounds() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        assert_eq!(cell_bounds(entity), BoundsInt::default());

        assert_eq!(set_tile(entity, IVec3::new(2, -1, 5), 0, 0), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), bounds([2, -1, 5], [1, 1, 1]));
        assert_eq!(set_tile(entity, IVec3::new(-1, 1, 0), 1, 0), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), bounds([-1, -1, 0], [4, 3, 6]));

        // Clearing a cell outside the bounds leaves them alone.
        assert_eq!(
            set_tile(entity, IVec3::new(40, 0, 0), -1, 0),
            StatusCode::Ok
        );
        assert_eq!(cell_bounds(entity), bounds([-1, -1, 0], [4, 3, 6]));

        // A tile the bounds cannot grow to hold is refused, not wrapped.
        assert_eq!(
            set_tile(entity, IVec3::new(i32::MAX, 0, 0), 0, 0),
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
        let cell = IVec3::new(3, 0, -2);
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
        assert_eq!(tile_at(entity, IVec3::new(-50, 50, 50)), (-1, 0));
    })
    .expect("no world is bound");
}

#[test]
fn ffi_cell_writes_reject_bad_ids_orientations_and_pointers() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let cell = IVec3::ZERO;
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[(cell, TileCell3D::new(1, orientation(2)))],
        );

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

        let mut turn = 0u8;
        assert_eq!(
            unsafe { acacia_tilemap3d_get_tile(entity, 0, 0, 0, std::ptr::null_mut(), &mut turn) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_tilemap3d_get_cell_bounds(entity, std::ptr::null_mut()) },
            StatusCode::InvalidArgument
        );
        let mut count = 0i32;
        assert_eq!(
            unsafe { acacia_tilemap3d_get_used_cells(entity, std::ptr::null_mut(), 1, &mut count) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_tilemap3d_get_used_cells_by_tile(
                    entity,
                    -1,
                    std::ptr::null_mut(),
                    0,
                    &mut count,
                )
            },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_missing_component_and_dead_entity_report_their_status() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bare = acacia_entity_create();
        let (mut tile, mut turn) = (0i32, 0u8);
        assert_eq!(
            unsafe { acacia_tilemap3d_get_tile(bare, 0, 0, 0, &mut tile, &mut turn) },
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            set_tile(bare, IVec3::ZERO, -1, 0),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_tilemap3d_set_cast_shadows(bare, 1),
            StatusCode::ComponentNotFound
        );

        let entity = spawn_tilemap(loaded_tileset(), &[]);
        assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_tilemap3d_get_tile(entity, 0, 0, 0, &mut tile, &mut turn) },
            StatusCode::EntityDead
        );
        assert_eq!(
            acacia_tilemap3d_clear_all_cells(entity),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_set_tile_requires_a_loaded_tileset_only_for_real_ids() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bare = Handle::<Tileset3D>::new(AssetId::new());
        let cell = IVec3::new(1, 1, 1);
        let entity = spawn_tilemap(
            bare,
            &[(cell, TileCell3D::new(0, CellOrientation::IDENTITY))],
        );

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
        assert_eq!(tile_at(entity, IVec3::new(1, 0, 2)), (0, 4));

        let mut count = -1;
        assert_eq!(
            unsafe { acacia_tilemap3d_get_used_cell_count(entity, &mut count) },
            StatusCode::Ok
        );
        assert_eq!(count, 6);
        let mut every: Vec<IVec3> = area.cells().collect();
        every.sort_by_key(|c| (c.x, c.y, c.z));
        assert_eq!(used_cells(entity, None), every);

        // A short buffer receives the count only.
        let mut out = [i32::MIN; 3];
        let mut short = -1;
        assert_eq!(
            unsafe { acacia_tilemap3d_get_used_cells(entity, out.as_mut_ptr(), 1, &mut short) },
            StatusCode::Ok
        );
        assert_eq!((short, out), (6, [i32::MIN; 3]));

        assert_eq!(set_tile(entity, IVec3::new(0, 0, 1), 1, 0), StatusCode::Ok);
        assert_eq!(used_cells(entity, Some(1)), vec![IVec3::new(0, 0, 1)]);
        assert_eq!(used_cells(entity, Some(0)).len(), 5);
        assert!(used_cells(entity, Some(7)).is_empty());

        // Filling with -1 clears the box; the bounds stay.
        assert_eq!(
            box_fill(entity, bounds([0, 0, 0], [2, 1, 2]), -1, 0),
            StatusCode::Ok
        );
        assert_eq!(
            used_cells(entity, None),
            vec![IVec3::new(0, 0, 2), IVec3::new(1, 0, 2)]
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
            &[(IVec3::ZERO, one), (IVec3::new(3, 2, 1), one)],
        );
        assert_eq!(cell_bounds(entity), bounds([0, 0, 0], [4, 3, 2]));

        assert_eq!(
            resize_bounds(entity, bounds([1, 1, 1], [4, 4, 4])),
            StatusCode::Ok
        );
        assert_eq!(cell_bounds(entity), bounds([1, 1, 1], [4, 4, 4]));
        assert_eq!(tile_at(entity, IVec3::ZERO), (-1, 0));
        assert_eq!(tile_at(entity, IVec3::new(3, 2, 1)), (1, 0));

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
        let entity = spawn_tilemap(loaded_tileset(), &[(IVec3::ZERO, one)]);
        let next = IVec3::new(1, 0, 0);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(set_tile(entity, IVec3::ZERO, 0, 5), StatusCode::Ok);
        assert_eq!(tile_at(entity, IVec3::ZERO), (0, 5));
        assert_eq!(
            box_fill(entity, bounds([0, 0, 0], [2, 1, 1]), 1, 0),
            StatusCode::Ok
        );
        assert_eq!(tile_at(entity, IVec3::ZERO), (1, 0));
        assert_eq!(tile_at(entity, next), (1, 0));
        assert_eq!(acacia_tilemap3d_clear_all_cells(entity), StatusCode::Ok);
        assert_eq!(tile_at(entity, IVec3::ZERO), (-1, 0));
        assert_eq!(set_tile(entity, next, 0, 3), StatusCode::Ok);
        assert_eq!(tile_at(entity, next), (0, 3));
        assert_eq!(
            resize_bounds(entity, bounds([1, 0, 0], [1, 1, 1])),
            StatusCode::Ok
        );
        assert_eq!(tile_at(entity, next), (0, 3));
        assert_eq!(tile_at(entity, IVec3::ZERO), (-1, 0));
        assert_eq!(acacia_tilemap3d_compress_bounds(entity), StatusCode::Ok);

        let size = Vec3::splat(2.0);
        assert_eq!(
            acacia_tilemap3d_set_cell_size(entity, ffi(size)),
            StatusCode::Ok
        );
        assert_eq!(acacia_tilemap3d_set_cast_shadows(entity, 0), StatusCode::Ok);
        let mut out = ffi(Vec3::NAN);
        assert_eq!(
            unsafe { acacia_tilemap3d_get_cell_size(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(vec3(out), size);
        let mut cast = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap3d_get_cast_shadows(entity, &mut cast) },
            StatusCode::Ok
        );
        assert_eq!(cast, 0);

        // Bad writes are still refused at call time.
        assert_eq!(set_tile(entity, next, 9, 0), StatusCode::InvalidArgument);
        assert_eq!(
            set_tile(entity, IVec3::new(i32::MAX, 0, 0), 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap3d_set_cell_size(entity, ffi(Vec3::ZERO)),
            StatusCode::InvalidArgument
        );

        // Bounds and the live component stay committed until the flush.
        assert_eq!(cell_bounds(entity), bounds([0, 0, 0], [1, 1, 1]));
        scope.with_mut(|world| {
            live(world, entity, |t| {
                assert_eq!(t.get_tile(IVec3::ZERO), one);
                assert_eq!(t.cell_size(), Vec3::ONE);
                assert!(t.cast_shadows());
            });
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(tile_at(entity, next), (0, 3));
        scope.with_mut(|world| {
            live(world, entity, |t| {
                assert_eq!(t.get_tile(IVec3::ZERO), TileCell3D::EMPTY);
                assert_eq!(t.get_tile(next), TileCell3D::new(0, orientation(3)));
                assert_eq!(t.cell_bounds(), bounds([1, 0, 0], [1, 1, 1]));
                assert_eq!(t.used_cell_count(), 1);
                assert_eq!(t.cell_size(), size);
                assert!(!t.cast_shadows());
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
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tilemap3d");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the tilemap3d sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered tilemap3d FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "tilemap3d");
    assert_eq!(DOMAIN_FFI_EXPORTS.len(), 40);
}
