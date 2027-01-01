use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{BoundsInt, ShadowCastingMode, Vector3, Vector3Int};
use glam::{IVec3, Quat, Vec3};

use crate::{CellOrientation, TileCell3D, Tilemap3D, Tilemap3DSettingError, TilemapCellLayout};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

#[test]
fn new_tilemap3d_has_unit_cells_centred_tiles_and_shadows() {
    let tilemap = Tilemap3D::new();
    assert_eq!(tilemap.cell_size(), Vector3::ONE);
    assert_eq!(tilemap.tile_anchor(), Vector3::splat(0.5));
    assert_eq!(tilemap.shadow_casting_mode(), ShadowCastingMode::On);
    assert!(tilemap.receive_shadows());
    assert_eq!(tilemap.cell_layout(), TilemapCellLayout::Square);
    assert_eq!(tilemap.stagger_axis(), TilemapStaggerAxis::Y);
    assert_eq!(tilemap.stagger_index(), TilemapStaggerIndex::Odd);
    assert_eq!(tilemap.hex_side_length(), 0.0);
    assert_eq!(tilemap.cell_bounds(), BoundsInt::default());
    assert_eq!(tilemap.used_cell_count(), 0);
}

#[test]
fn tile_to_world_returns_the_centre_and_world_to_tile_inverts_it() {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vector3::new(2.0, 1.0, 0.5)).unwrap();
    tilemap.set_tile_anchor(Vector3::ZERO).unwrap();
    assert_eq!(tilemap.tile_to_local(Vector3Int::ZERO), Vector3::new(1.0, 0.5, 0.25));
    assert_eq!(
        tilemap.tile_to_local(Vector3Int::new(-1, 2, -3)),
        Vector3::new(-1.0, 2.5, -1.25)
    );
    assert_eq!(
        tilemap.local_to_tile(Vector3::new(-0.01, 0.0, 0.49)),
        Vector3Int::new(-1, 0, 0)
    );
    assert_eq!(
        tilemap.local_to_tile(Vector3::new(3.99, -0.5, -0.5)),
        Vector3Int::new(1, -1, -1)
    );

    let transform = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(10.0, 0.0, -4.0))
        .with_local_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_script())
        .with_local_scale(Vector3::splat(2.0))
        .to_world();
    let centre = tilemap.cell_to_world(IVec3::ZERO, &transform);
    assert!(centre.abs_diff_eq(Vec3::new(10.5, 1.0, -6.0), 1e-5), "{centre}");
    for cell in [IVec3::ZERO, IVec3::new(-3, 7, 2), IVec3::new(100, -40, -1000)] {
        let world = tilemap.cell_to_world(cell, &transform);
        assert_eq!(tilemap.world_to_cell(world, &transform), Some(cell), "{cell}");
    }

    let flat = acacia_ecs::engine::world_transform_3d(
        transform.position().to_glam(),
        transform.rotation().to_glam(),
        Vec3::new(1.0, 0.0, 1.0),
    );
    assert_eq!(tilemap.world_to_cell(Vec3::ZERO, &flat), None);
    assert_eq!(tilemap.world_to_cell(Vec3::NAN, &transform), None);
}

#[test]
fn tile_placement_puts_the_anchor_in_the_cell_and_turns_the_tile() {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vector3::splat(2.0)).unwrap();
    let identity = tilemap.tile_placement(Vector3Int::new(1, 0, -1), CellOrientation::IDENTITY);
    assert_eq!(
        identity.to_glam().transform_point3(Vec3::ZERO),
        Vec3::new(3.0, 1.0, -1.0)
    );
    assert_eq!(identity.to_glam().transform_vector3(Vec3::X), Vec3::X);

    let turned = CellOrientation::IDENTITY.rotate_y(1);
    let placement = tilemap.tile_placement(Vector3Int::ZERO, turned);
    assert_eq!(placement.to_glam().transform_point3(Vec3::ZERO), Vec3::ONE);
    assert_eq!(placement.to_glam().transform_vector3(Vec3::X), Vec3::NEG_Z);

    tilemap.set_tile_anchor(Vector3::new(0.5, 0.0, 0.5)).unwrap();
    let floor = tilemap.tile_placement(Vector3Int::ZERO, CellOrientation::IDENTITY);
    assert_eq!(floor.to_glam().transform_point3(Vec3::ZERO), Vec3::new(1.0, 0.0, 1.0));
}

#[test]
fn settings_refuse_bad_values_and_restamp_every_chunk() {
    let mut tilemap = Tilemap3D::new();
    tilemap
        .set_tile(Vector3Int::ZERO, TileCell3D::new(1, CellOrientation::IDENTITY))
        .unwrap();
    tilemap
        .set_tile(Vector3Int::new(32, 0, 0), TileCell3D::new(1, CellOrientation::IDENTITY))
        .unwrap();
    let chunk_revisions = |tilemap: &Tilemap3D| -> Vec<u64> {
        let cells = tilemap.cells();
        cells
            .chunk_keys()
            .into_iter()
            .map(|key| cells.chunk_by_key(key).unwrap().revision())
            .collect()
    };

    for bad in [
        Vec3::ZERO,
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(1.0, f32::INFINITY, 1.0),
    ] {
        assert_eq!(
            tilemap.set_cell_size(bad.to_script()),
            Err(Tilemap3DSettingError::CellSize(bad.to_script()))
        );
    }
    let bad_anchor = Vec3::new(0.0, f32::NAN, 0.0);
    assert!(matches!(
        tilemap.set_tile_anchor(bad_anchor.to_script()),
        Err(Tilemap3DSettingError::TileAnchor(_))
    ));
    assert_eq!(
        tilemap.set_hex_side_length(-0.5),
        Err(Tilemap3DSettingError::HexSideLength(-0.5))
    );
    assert!(matches!(
        tilemap.set_hex_side_length(f32::INFINITY),
        Err(Tilemap3DSettingError::HexSideLength(_))
    ));
    assert_eq!(tilemap.hex_side_length(), 0.0);
    assert_eq!(tilemap.cell_size(), Vector3::ONE);
    assert_eq!(tilemap.tile_anchor(), Vector3::splat(0.5));

    let revision = tilemap.content_revision();
    tilemap.set_cell_size(Vector3::ONE).unwrap();
    tilemap.set_shadow_casting_mode(ShadowCastingMode::On);
    tilemap.set_receive_shadows(true);
    tilemap.set_cell_layout(TilemapCellLayout::Square);
    tilemap.set_stagger_axis(TilemapStaggerAxis::Y);
    tilemap.set_stagger_index(TilemapStaggerIndex::Odd);
    tilemap.set_hex_side_length(0.0).unwrap();
    assert_eq!(
        tilemap.content_revision(),
        revision,
        "unchanged settings change nothing"
    );

    let changes: [fn(&mut Tilemap3D); 8] = [
        |t| t.set_cell_size(Vector3::splat(2.0)).unwrap(),
        |t| t.set_tile_anchor(Vector3::ZERO).unwrap(),
        |t| t.set_shadow_casting_mode(ShadowCastingMode::TwoSided),
        |t| t.set_receive_shadows(false),
        |t| t.set_cell_layout(TilemapCellLayout::Hexagonal),
        |t| t.set_stagger_axis(TilemapStaggerAxis::X),
        |t| t.set_stagger_index(TilemapStaggerIndex::Even),
        |t| t.set_hex_side_length(1.0).unwrap(),
    ];
    for change in changes {
        let before = tilemap.content_revision();
        change(&mut tilemap);
        assert!(tilemap.content_revision() > before);
        assert!(
            chunk_revisions(&tilemap)
                .iter()
                .all(|&r| r == tilemap.content_revision())
        );
    }
}

/// A hexagonal tilemap of 2 by 1 by 2 cells with a side of 1.
fn hexagonal(axis: TilemapStaggerAxis, index: TilemapStaggerIndex) -> Tilemap3D {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vector3::new(2.0, 1.0, 2.0)).unwrap();
    tilemap.set_cell_layout(TilemapCellLayout::Hexagonal);
    tilemap.set_stagger_axis(axis);
    tilemap.set_stagger_index(index);
    tilemap.set_hex_side_length(1.0).unwrap();
    tilemap
}

#[test]
fn hexagonal_cells_sit_in_offset_rows_along_z() {
    let tilemap = hexagonal(TilemapStaggerAxis::Y, TilemapStaggerIndex::Odd);
    // Rows are 1.5 apart along +Z and odd rows shift half a cell along +X;
    // cell (0, 0, 0)'s box starts at the origin.
    assert_eq!(tilemap.tile_to_local(Vector3Int::ZERO), Vector3::new(1.0, 0.5, 1.0));
    assert_eq!(
        tilemap.tile_to_local(Vector3Int::new(0, 0, 1)),
        Vector3::new(2.0, 0.5, 2.5)
    );
    assert_eq!(
        tilemap.tile_to_local(Vector3Int::new(1, 2, 0)),
        Vector3::new(3.0, 2.5, 1.0)
    );
    // A point inside row 0's lower right side stays in row 0; past it, it
    // lands in row 1.
    assert_eq!(tilemap.local_to_tile(Vector3::new(1.9, 0.0, 1.4)), Vector3Int::ZERO);
    assert_eq!(
        tilemap.local_to_tile(Vector3::new(1.9, 0.0, 1.9)),
        Vector3Int::new(0, 0, 1)
    );
    assert_eq!(
        tilemap.local_to_tile(Vector3::new(2.0, -0.1, 2.1)),
        Vector3Int::new(0, -1, 1)
    );

    let columns = hexagonal(TilemapStaggerAxis::X, TilemapStaggerIndex::Even);
    // Columns are 1.5 apart along +X, and odd columns sit half a cell
    // further along -Z than the even ones.
    assert_eq!(columns.tile_to_local(Vector3Int::ZERO), Vector3::new(1.0, 0.5, 1.0));
    assert_eq!(
        columns.tile_to_local(Vector3Int::new(1, 0, 0)),
        Vector3::new(2.5, 0.5, 0.0)
    );
}

#[test]
fn hexagonal_tile_placement_offsets_the_anchor_from_the_centre() {
    let mut tilemap = hexagonal(TilemapStaggerAxis::Y, TilemapStaggerIndex::Odd);
    tilemap.set_tile_anchor(Vector3::new(0.5, 0.0, 0.5)).unwrap();
    let placement = tilemap.tile_placement(Vector3Int::new(0, 0, 1), CellOrientation::IDENTITY);
    assert_eq!(
        placement.to_glam().transform_point3(Vec3::ZERO),
        Vec3::new(2.0, 0.0, 2.5)
    );
}

#[test]
fn neighbors_list_face_sharing_cells_first() {
    let square = Tilemap3D::new();
    let around: Vec<Vector3Int> = square.neighbors(Vector3Int::new(4, 5, 6)).collect();
    let steps: Vec<IVec3> = around
        .iter()
        .map(|&cell| cell.to_glam() - IVec3::new(4, 5, 6))
        .collect();
    assert_eq!(
        steps,
        [
            IVec3::X,
            IVec3::NEG_Z,
            IVec3::NEG_X,
            IVec3::Z,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::new(1, 0, -1),
            IVec3::new(-1, 0, -1),
            IVec3::new(-1, 0, 1),
            IVec3::new(1, 0, 1),
        ]
    );

    let tilemap = hexagonal(TilemapStaggerAxis::Y, TilemapStaggerIndex::Odd);
    let around: Vec<Vector3Int> = tilemap.neighbors(Vector3Int::ZERO).collect();
    assert_eq!(
        around,
        [
            IVec3::new(1, 0, 0),
            IVec3::new(0, 0, -1),
            IVec3::new(-1, 0, -1),
            IVec3::new(-1, 0, 0),
            IVec3::new(-1, 0, 1),
            IVec3::new(0, 0, 1),
            IVec3::Y,
            IVec3::NEG_Y,
        ]
        .to_script()
    );
    assert_eq!(
        tilemap.neighbors(Vector3Int::new(i32::MAX, 0, 0)).next(),
        Some(IVec3::new(i32::MIN, 0, 0)).to_script()
    );
}

proptest::proptest! {
    #[test]
    fn hexagonal_centres_map_back_to_their_cells(
        x in -500..500_i32,
        y in -500..500_i32,
        z in -500..500_i32,
        axis_x: bool,
        even: bool,
        side in 0.0..3.0_f32,
    ) {
        let axis = if axis_x { TilemapStaggerAxis::X } else { TilemapStaggerAxis::Y };
        let index = if even { TilemapStaggerIndex::Even } else { TilemapStaggerIndex::Odd };
        let mut tilemap = hexagonal(axis, index);
        tilemap.set_hex_side_length(side).unwrap();
        let cell = IVec3::new(x, y, z);
        proptest::prop_assert_eq!(tilemap.local_to_tile(tilemap.tile_to_local(cell.to_script())), cell.to_script());
        for next in tilemap.neighbors(cell.to_script()) {
            proptest::prop_assert!(tilemap.neighbors(next).any(|back| back.to_glam() == cell), "{next} lists {cell}");
        }
    }
}
