use acacia_ecs::transform3d::GlobalTransform3D;
use glam::{IVec3, Quat, Vec3};

use crate::bounds_int::BoundsInt;
use crate::tilemap3d::{CellOrientation, TileCell3D, Tilemap3D, Tilemap3DSettingError};

#[test]
fn new_tilemap3d_has_unit_cells_centred_tiles_and_shadows() {
    let tilemap = Tilemap3D::new();
    assert_eq!(tilemap.cell_size(), Vec3::ONE);
    assert_eq!(tilemap.tile_anchor(), Vec3::splat(0.5));
    assert!(tilemap.cast_shadows());
    assert_eq!(tilemap.cell_bounds(), BoundsInt::default());
    assert_eq!(tilemap.used_cell_count(), 0);
}

#[test]
fn tile_to_world_returns_the_centre_and_world_to_tile_inverts_it() {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vec3::new(2.0, 1.0, 0.5)).unwrap();
    tilemap.set_tile_anchor(Vec3::ZERO).unwrap();
    assert_eq!(
        tilemap.tile_to_local(IVec3::ZERO),
        Vec3::new(1.0, 0.5, 0.25)
    );
    assert_eq!(
        tilemap.tile_to_local(IVec3::new(-1, 2, -3)),
        Vec3::new(-1.0, 2.5, -1.25)
    );
    assert_eq!(
        tilemap.local_to_tile(Vec3::new(-0.01, 0.0, 0.49)),
        IVec3::new(-1, 0, 0)
    );
    assert_eq!(
        tilemap.local_to_tile(Vec3::new(3.99, -0.5, -0.5)),
        IVec3::new(1, -1, -1)
    );

    let transform = GlobalTransform3D {
        position: Vec3::new(10.0, 0.0, -4.0),
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        scale: Vec3::splat(2.0),
    };
    let centre = tilemap.tile_to_world(IVec3::ZERO, &transform);
    assert!(
        centre.abs_diff_eq(Vec3::new(10.5, 1.0, -6.0), 1e-5),
        "{centre}"
    );
    for cell in [
        IVec3::ZERO,
        IVec3::new(-3, 7, 2),
        IVec3::new(100, -40, -1000),
    ] {
        let world = tilemap.tile_to_world(cell, &transform);
        assert_eq!(
            tilemap.world_to_tile(world, &transform),
            Some(cell),
            "{cell}"
        );
    }

    let flat = GlobalTransform3D {
        scale: Vec3::new(1.0, 0.0, 1.0),
        ..transform
    };
    assert_eq!(tilemap.world_to_tile(Vec3::ZERO, &flat), None);
    assert_eq!(tilemap.world_to_tile(Vec3::NAN, &transform), None);
}

#[test]
fn tile_placement_puts_the_anchor_in_the_cell_and_turns_the_tile() {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vec3::splat(2.0)).unwrap();
    let identity = tilemap.tile_placement(IVec3::new(1, 0, -1), CellOrientation::IDENTITY);
    assert_eq!(
        identity.transform_point3(Vec3::ZERO),
        Vec3::new(3.0, 1.0, -1.0)
    );
    assert_eq!(identity.transform_vector3(Vec3::X), Vec3::X);

    let turned = CellOrientation::IDENTITY.rotate_y(1);
    let placement = tilemap.tile_placement(IVec3::ZERO, turned);
    assert_eq!(placement.transform_point3(Vec3::ZERO), Vec3::ONE);
    assert_eq!(placement.transform_vector3(Vec3::X), Vec3::NEG_Z);

    tilemap.set_tile_anchor(Vec3::new(0.5, 0.0, 0.5)).unwrap();
    let floor = tilemap.tile_placement(IVec3::ZERO, CellOrientation::IDENTITY);
    assert_eq!(floor.transform_point3(Vec3::ZERO), Vec3::new(1.0, 0.0, 1.0));
}

#[test]
fn settings_refuse_bad_values_and_restamp_every_chunk() {
    let mut tilemap = Tilemap3D::new();
    tilemap
        .set_tile(IVec3::ZERO, TileCell3D::new(1, CellOrientation::IDENTITY))
        .unwrap();
    tilemap
        .set_tile(
            IVec3::new(32, 0, 0),
            TileCell3D::new(1, CellOrientation::IDENTITY),
        )
        .unwrap();
    let chunk_revisions = |tilemap: &Tilemap3D| -> Vec<u64> {
        let cells = tilemap.cells();
        cells
            .chunk_keys()
            .into_iter()
            .map(|key| cells.chunk(key).unwrap().revision())
            .collect()
    };

    for bad in [
        Vec3::ZERO,
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(1.0, f32::INFINITY, 1.0),
    ] {
        assert_eq!(
            tilemap.set_cell_size(bad),
            Err(Tilemap3DSettingError::CellSize(bad))
        );
    }
    let bad_anchor = Vec3::new(0.0, f32::NAN, 0.0);
    assert!(matches!(
        tilemap.set_tile_anchor(bad_anchor),
        Err(Tilemap3DSettingError::TileAnchor(_))
    ));
    assert_eq!(tilemap.cell_size(), Vec3::ONE);
    assert_eq!(tilemap.tile_anchor(), Vec3::splat(0.5));

    let revision = tilemap.revision();
    tilemap.set_cell_size(Vec3::ONE).unwrap();
    tilemap.set_cast_shadows(true);
    assert_eq!(
        tilemap.revision(),
        revision,
        "unchanged settings change nothing"
    );

    let changes: [fn(&mut Tilemap3D); 3] = [
        |t| t.set_cell_size(Vec3::splat(2.0)).unwrap(),
        |t| t.set_tile_anchor(Vec3::ZERO).unwrap(),
        |t| t.set_cast_shadows(false),
    ];
    for change in changes {
        let before = tilemap.revision();
        change(&mut tilemap);
        assert!(tilemap.revision() > before);
        assert!(
            chunk_revisions(&tilemap)
                .iter()
                .all(|&r| r == tilemap.revision())
        );
    }
}
