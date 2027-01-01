use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Quaternion, Vector3, Vector3Int};
use glam::{IVec3, Quat, Vec3};
use proptest::prelude::*;

use crate::{CellHit, CellOrientation, TileCell3D, TileData3D, Tilemap3D, TilemapCellLayout};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

fn tile(id: u32) -> TileCell3D {
    TileCell3D::new(id, CellOrientation::IDENTITY)
}

fn data(cells: &[(IVec3, u32)]) -> TileData3D {
    let mut data = TileData3D::new();
    for &(cell, id) in cells {
        data.set_tile(cell.to_script(), tile(id)).unwrap();
    }
    data
}

fn hit(cell: IVec3, normal: IVec3, distance: f32, id: u32) -> Option<CellHit> {
    Some(CellHit {
        cell: cell.to_script(),
        normal: normal.to_script(),
        distance,
        value: tile(id),
    })
}

#[test]
fn ray_reports_the_first_occupied_cell_and_its_face() {
    let data = data(&[(IVec3::new(3, 0, 0), 1), (IVec3::new(5, 0, 0), 2)]);
    let centre = Vec3::splat(0.5);
    assert_eq!(
        data.raycast(centre.to_script(), Vector3::UNIT_X, Vector3::ONE, 100.0),
        hit(IVec3::new(3, 0, 0), IVec3::NEG_X, 2.5, 1)
    );
    // From the far side the nearer cell is the other one.
    assert_eq!(
        data.raycast(Vector3::new(9.5, 0.5, 0.5), -Vector3::UNIT_X, Vector3::ONE, 100.0),
        hit(IVec3::new(5, 0, 0), IVec3::X, 3.5, 2)
    );
    // From above, outside the bounds: the top face, in local units of
    // wide cells.
    assert_eq!(
        data.raycast(
            Vector3::new(7.0, 10.0, 0.5),
            (Vec3::NEG_Y * 3.0).to_script(),
            Vector3::new(2.0, 1.0, 1.0),
            100.0
        ),
        hit(IVec3::new(3, 0, 0), IVec3::Y, 9.0, 1)
    );
    // A ray that starts inside a tile hits it at once, through no face.
    assert_eq!(
        data.raycast(Vector3::new(3.25, 0.5, 0.5), Vector3::UNIT_Y, Vector3::ONE, 100.0),
        hit(IVec3::new(3, 0, 0), IVec3::ZERO, 0.0, 1)
    );
    assert_eq!(
        data.raycast(centre.to_script(), Vector3::UNIT_Y, Vector3::ONE, 100.0),
        None
    );
    assert_eq!(
        data.raycast(centre.to_script(), Vector3::ZERO, Vector3::ONE, 100.0),
        None
    );
    assert_eq!(
        data.raycast(centre.to_script(), Vector3::UNIT_X, Vector3::ZERO, 100.0),
        None
    );
    assert_eq!(
        TileData3D::new().raycast(centre.to_script(), Vector3::UNIT_X, Vector3::ONE, 100.0),
        None
    );
}

#[test]
fn tilemap_ray_walks_in_world_space_and_measures_world_distance() {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vector3::new(1.0, 0.5, 1.0)).unwrap();
    tilemap.set_tile(Vector3Int::new(3, 0, 0), tile(4)).unwrap();
    let transform = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(10.0, 0.0, 0.0))
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::splat(2.0))
        .to_world();
    // Cell 3 starts at local x 3, world x 16.
    let found = tilemap.raycast_world(Vec3::new(0.0, 0.5, 1.0), Vec3::X, 100.0, &transform);
    assert_eq!(found, hit(IVec3::new(3, 0, 0), IVec3::NEG_X, 16.0, 4));
    assert_eq!(
        tilemap.raycast_world(Vec3::new(0.0, 0.5, 1.0), Vec3::X, 15.0, &transform),
        None
    );

    // Turned a quarter about y, local +x points along world -z, so the
    // tile spans world z -8 to -6. The normal stays in cell coordinates.
    let turned = acacia_ecs::engine::world_transform_3d(
        transform.position().to_glam(),
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        transform.scale().to_glam(),
    );
    let found = tilemap
        .raycast_world(Vec3::new(11.0, 0.5, 20.0), Vec3::NEG_Z, 100.0, &turned)
        .expect("the turned tile is hit");
    assert_eq!(
        (found.cell, found.normal),
        (Vector3Int::new(3, 0, 0), -Vector3Int::RIGHT)
    );
    assert!((found.distance - 26.0).abs() < 1e-4, "{found:?}");

    let flat = acacia_ecs::engine::world_transform_3d(
        transform.position().to_glam(),
        transform.rotation().to_glam(),
        Vec3::new(1.0, 0.0, 1.0),
    );
    assert_eq!(tilemap.raycast_world(Vec3::ZERO, Vec3::X, 100.0, &flat), None);
}

#[test]
fn ray_skips_unallocated_chunks() {
    // A thousand empty chunks, and one emptied chunk that stays allocated,
    // between the ray and the far tile.
    let far = IVec3::new(16_000, 0, 0);
    let mut data = data(&[(IVec3::new(-1, 0, 0), 1), (far, 2), (IVec3::new(8_000, 0, 0), 3)]);
    data.set_tile(Vector3Int::new(8_000, 0, 0), TileCell3D::EMPTY).unwrap();
    assert_eq!(
        data.raycast(
            Vector3::new(0.5, 0.5, 0.5),
            Vector3::UNIT_X,
            Vector3::ONE,
            f32::INFINITY
        ),
        hit(far, IVec3::NEG_X, 15_999.5, 2)
    );

    // A slanted ray from far outside the bounds crosses chunks on every
    // axis on its way to a tile.
    let target = IVec3::new(200, -150, 90);
    let data = data_with(target);
    let origin = Vec3::new(-1_000.3, 700.2, -400.1);
    let aim = target.as_vec3() + Vec3::new(0.3, 0.6, 0.4);
    let found = data
        .raycast(
            origin.to_script(),
            (aim - origin).to_script(),
            Vector3::ONE,
            f32::INFINITY,
        )
        .expect("the slanted ray reaches the tile");
    assert_eq!(found.cell, target.to_script());
    assert_ne!(found.normal, Vector3Int::ZERO);
    let entry = scan(&[(target, 7)], origin, aim - origin, Vec3::ONE, f32::INFINITY).unwrap();
    assert!((found.distance - entry).abs() < 1e-2, "{found:?} vs {entry}");
    // The same ray aimed a tile to the side misses.
    let wide = aim + Vec3::new(0.0, 0.0, 1.0);
    assert_eq!(
        data.raycast(
            origin.to_script(),
            (wide - origin).to_script(),
            Vector3::ONE,
            f32::INFINITY
        ),
        None
    );
}

/// One tile at `target`, inside bounds that span empty chunks on every axis.
fn data_with(target: IVec3) -> TileData3D {
    let mut data = data(&[(target, 7), (IVec3::new(-40, 30, -40), 8)]);
    data.set_tile(Vector3Int::new(-40, 30, -40), TileCell3D::EMPTY).unwrap();
    data
}

#[test]
fn ray_respects_max_distance() {
    let data = data(&[(IVec3::new(5, 0, 0), 1)]);
    let origin = Vec3::splat(0.5);
    assert_eq!(
        data.raycast(origin.to_script(), Vector3::UNIT_X, Vector3::ONE, 4.4),
        None
    );
    assert_eq!(
        data.raycast(origin.to_script(), Vector3::UNIT_X, Vector3::ONE, 4.5),
        hit(IVec3::new(5, 0, 0), IVec3::NEG_X, 4.5, 1)
    );
    // Wider cells push the tile further away.
    assert_eq!(
        data.raycast(origin.to_script(), Vector3::UNIT_X, Vector3::splat(2.0), 8.5),
        None
    );
    assert_eq!(
        data.raycast(origin.to_script(), Vector3::UNIT_X, Vector3::ONE, f32::NAN),
        None
    );
    assert_eq!(
        data.raycast(origin.to_script(), Vector3::UNIT_X, Vector3::ONE, -1.0),
        None
    );
    assert_eq!(
        data.raycast(origin.to_script(), Vector3::UNIT_X, Vector3::ONE, 0.0),
        None,
        "a zero reach hits only a tile the ray starts in"
    );
}

/// The nearest entry distance of the ray into any occupied cell box,
/// testing every cell: the walk must agree with it.
fn scan(cells: &[(IVec3, u32)], origin: Vec3, direction: Vec3, size: Vec3, reach: f32) -> Option<f32> {
    let direction = direction.normalize();
    cells
        .iter()
        .filter_map(|&(cell, _)| {
            let low = cell.as_vec3() * size;
            let high = low + size;
            let a = (low - origin) / direction;
            let b = (high - origin) / direction;
            let enter = a.min(b).max_element().max(0.0);
            let leave = a.max(b).min_element();
            (enter <= leave && enter <= reach).then_some(enter)
        })
        .min_by(f32::total_cmp)
}

#[test]
fn ray_starting_on_bounds_boundary_keeps_zero_normal() {
    let data = data(&[(IVec3::ZERO, 1)]);
    assert_eq!(
        data.raycast(Vector3::new(0.0, 0.5, 0.5), Vector3::UNIT_X, Vector3::ONE, 10.0),
        hit(IVec3::ZERO, IVec3::ZERO, 0.0, 1)
    );
}

proptest! {
    #[test]
    fn ray_matches_a_scan_of_every_cell(
        cells in prop::collection::vec(((-40..40, -40..40, -40..40), 0..4_u32), 1..24),
        origin in (-60.0..60.0_f32, -60.0..60.0_f32, -60.0..60.0_f32),
        direction in (-1.0..1.0_f32, -1.0..1.0_f32, -1.0..1.0_f32),
        size in (0.5..2.0_f32, 0.5..2.0_f32, 0.5..2.0_f32),
        reach in 0.0..300.0_f32,
    ) {
        let direction = Vec3::from(direction);
        prop_assume!(direction.length() > 0.1 && direction.abs().min_element() > 1e-3);
        let cells: Vec<(IVec3, u32)> = cells
            .into_iter()
            .map(|((x, y, z), id)| (IVec3::new(x, y, z), id))
            .collect();
        let (origin, size) = (Vec3::from(origin), Vec3::from(size));
        let data = data(&cells);
        let walked = data.raycast(origin.to_script(), direction.to_script(), size.to_script(), reach);
        let scanned = scan(&cells, origin, direction, size, reach);
        match (walked, scanned) {
            (None, None) => {}
            (Some(found), Some(distance)) => {
                prop_assert!((found.distance - distance).abs() < 1e-3 * (1.0 + distance), "{found:?} vs {distance}");
                prop_assert!(!data.get_tile(found.cell).is_empty());
            }
            other => prop_assert!(false, "walk and scan disagree: {other:?}"),
        }
    }
}

/// A hexagonal tilemap of 2 by 1 by 2 cells with a side of 1 holding
/// `cells`.
fn hexagonal(axis: TilemapStaggerAxis, index: TilemapStaggerIndex, cells: &[(IVec3, u32)]) -> Tilemap3D {
    let mut tilemap = Tilemap3D::new();
    tilemap.set_cell_size(Vector3::new(2.0, 1.0, 2.0)).unwrap();
    tilemap.set_cell_layout(TilemapCellLayout::Hexagonal);
    tilemap.set_stagger_axis(axis);
    tilemap.set_stagger_index(index);
    tilemap.set_hex_side_length(1.0).unwrap();
    for &(cell, id) in cells {
        tilemap.set_tile(cell.to_script(), tile(id)).unwrap();
    }
    tilemap
}

#[test]
fn hexagonal_ray_crosses_prism_faces_to_the_first_tile() {
    let tilemap = hexagonal(
        TilemapStaggerAxis::Y,
        TilemapStaggerIndex::Odd,
        &[(IVec3::new(2, 0, 0), 1), (IVec3::new(0, 0, 1), 2)],
    );
    let identity = acacia_ecs::Transform3D::identity().to_world();
    // Along row 0 from cell (0, 0, 0)'s centre: cell (2, 0, 0)'s flat side
    // is 3 away, entered from cell (1, 0, 0).
    let centre = tilemap.tile_to_local(Vector3Int::ZERO);
    assert_eq!(
        tilemap.raycast_world(centre.to_glam(), Vec3::X, 100.0, &identity),
        hit(IVec3::new(2, 0, 0), IVec3::NEG_X, 3.0, 1)
    );
    assert_eq!(tilemap.raycast_world(centre.to_glam(), Vec3::X, 2.9, &identity), None);
    // From above, outside the bounds: through the top of cell (0, 0, 1).
    assert_eq!(
        tilemap.raycast_world(Vec3::new(2.0, 10.0, 2.5), Vec3::NEG_Y, 100.0, &identity),
        hit(IVec3::new(0, 0, 1), IVec3::Y, 9.0, 2)
    );
    // Along a slanted side: from row 0 up-right into row 1, the normal
    // steps back to the cell the ray came from.
    let found = tilemap
        .raycast_world(centre.to_glam(), Vec3::new(0.5, 0.0, 1.5), 100.0, &identity)
        .expect("the ray reaches row 1");
    assert_eq!(
        (found.cell, found.normal),
        (Vector3Int::new(0, 0, 1), Vector3Int::new(0, 0, -1))
    );
    // A ray that starts inside a tile hits it at once, through no face.
    let inside = tilemap.tile_to_local(Vector3Int::new(2, 0, 0));
    assert_eq!(
        tilemap.raycast_world(inside.to_glam(), Vec3::Y, 100.0, &identity),
        hit(IVec3::new(2, 0, 0), IVec3::ZERO, 0.0, 1)
    );
    assert_eq!(
        tilemap.raycast_world(centre.to_glam(), Vec3::ZERO, 100.0, &identity),
        None
    );
    assert_eq!(
        tilemap.raycast_world(centre.to_glam(), Vec3::NEG_X, 100.0, &identity),
        None
    );
}

/// The faces of `cell`'s prism, built from the cell's outline: each an
/// outward unit normal and a point on the face.
fn prism_planes(tilemap: &Tilemap3D, cell: IVec3) -> Vec<(Vec3, Vec3)> {
    let size = tilemap.cell_size();
    let centre = tilemap.tile_to_local(cell.to_script());
    let ring: Vec<Vec3> = tilemap
        .hexagons()
        .unwrap()
        .outline(glam::IVec2::new(cell.x, cell.z))
        .into_iter()
        .map(|corner| Vec3::new(corner.x + size.x * 0.5, centre.y, size.z * 0.5 - corner.y))
        .collect();
    let mut planes: Vec<(Vec3, Vec3)> = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(&a, &b)| {
            let edge = b - a;
            let normal = Vec3::new(edge.z, 0.0, -edge.x).normalize();
            let outward = if normal.dot(centre.to_glam() - a) > 0.0 {
                -normal
            } else {
                normal
            };
            (outward, a)
        })
        .collect();
    planes.push((Vec3::Y, centre.to_glam() + Vec3::Y * size.y * 0.5));
    planes.push((Vec3::NEG_Y, centre.to_glam() - Vec3::Y * size.y * 0.5));
    planes
}

/// Every occupied cell whose prism the ray enters within `reach`, with the
/// distance it enters at, testing every cell: the walk must agree with the
/// nearest.
fn prism_entries(
    tilemap: &Tilemap3D,
    cells: &[(IVec3, u32)],
    origin: Vec3,
    direction: Vec3,
    reach: f32,
) -> Vec<(f32, IVec3)> {
    let direction = direction.normalize();
    cells
        .iter()
        .filter_map(|&(cell, _)| {
            let (mut enter, mut leave) = (0.0_f32, f32::INFINITY);
            for (normal, point) in prism_planes(tilemap, cell) {
                let height = normal.dot(origin - point);
                let speed = normal.dot(direction);
                if speed == 0.0 {
                    if height > 0.0 {
                        return None;
                    }
                    continue;
                }
                let at = -height / speed;
                if speed > 0.0 {
                    leave = leave.min(at);
                } else {
                    enter = enter.max(at);
                }
            }
            (enter <= leave && enter <= reach).then_some((enter, cell))
        })
        .collect()
}

/// Hold the walk to a scan of every prism: the same nearest distance and an
/// occupied cell; when one cell is nearest, that cell, and a normal naming
/// the cell whose prism holds the point the ray entered at.
fn walk_matches_the_scan(
    tilemap: &Tilemap3D,
    cells: &[(IVec3, u32)],
    origin: Vec3,
    direction: Vec3,
    reach: f32,
) -> Result<(), TestCaseError> {
    let identity = acacia_ecs::Transform3D::identity().to_world();
    let walked = tilemap.raycast_world(origin, direction, reach, &identity);
    let mut entries = prism_entries(tilemap, cells, origin, direction, reach);
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
    let tolerance = |distance: f32| 1e-3 * (1.0 + distance);
    match (walked, entries.first()) {
        (None, None) => {}
        (Some(found), Some(&(distance, nearest))) => {
            prop_assert!(
                (found.distance - distance).abs() < tolerance(distance),
                "{found:?} vs {distance}"
            );
            prop_assert!(!tilemap.get_tile(found.cell).is_empty());
            let alone = entries
                .iter()
                .find(|&&(_, cell)| cell != nearest)
                .is_none_or(|&(next, _)| next - distance > tolerance(distance));
            if alone {
                prop_assert_eq!(found.cell.to_glam(), nearest, "{:?} is not the nearest cell", found);
            }
            if found.distance > 0.0 {
                let from = found.cell + found.normal;
                prop_assert!(tilemap.neighbors(found.cell).any(|cell| cell == from));
                let entry = origin + direction.normalize() * found.distance;
                let holds = prism_planes(tilemap, from.to_glam())
                    .into_iter()
                    .all(|(normal, point)| normal.dot(entry - point) <= tolerance(distance));
                prop_assert!(holds, "{found:?}: the ray entered at {entry}, outside {from}");
            }
        }
        other => prop_assert!(false, "walk and scan disagree: {other:?}"),
    }
    Ok(())
}

proptest! {
    #[test]
    fn hexagonal_ray_matches_a_scan_of_every_prism(
        cells in prop::collection::vec(((-8..8, -3..3, -8..8), 0..4_u32), 1..16),
        origin in (-30.0..30.0_f32, -10.0..10.0_f32, -30.0..30.0_f32),
        direction in (-1.0..1.0_f32, -1.0..1.0_f32, -1.0..1.0_f32),
        size in (0.5..2.0_f32, 0.5..2.0_f32, 0.5..2.0_f32),
        side in 0.0..2.5_f32,
        axis_x: bool,
        even: bool,
        reach in 0.0..120.0_f32,
    ) {
        let direction = Vec3::from(direction);
        prop_assume!(direction.length() > 0.1 && direction.abs().min_element() > 1e-3);
        let cells: Vec<(IVec3, u32)> = cells
            .into_iter()
            .map(|((x, y, z), id)| (IVec3::new(x, y, z), id))
            .collect();
        let axis = if axis_x { TilemapStaggerAxis::X } else { TilemapStaggerAxis::Y };
        let index = if even { TilemapStaggerIndex::Even } else { TilemapStaggerIndex::Odd };
        let mut tilemap = hexagonal(axis, index, &cells);
        tilemap.set_cell_size(Vec3::from(size).to_script()).unwrap();
        tilemap.set_hex_side_length(side).unwrap();
        walk_matches_the_scan(&tilemap, &cells, Vec3::from(origin), direction, reach)?;
    }

    #[test]
    fn hexagonal_ray_finds_the_nearest_prism_in_a_crowded_map(
        filled in prop::collection::vec(any::<bool>(), 75),
        origin in (-4.0..14.0_f32, -2.0..7.0_f32, -4.0..14.0_f32),
        direction in (-1.0..1.0_f32, -1.0..1.0_f32, -1.0..1.0_f32),
        size in (0.5..2.0_f32, 0.5..2.0_f32, 0.5..2.0_f32),
        share in 0.5..2.0_f32,
        axis_x: bool,
        even: bool,
        reach in 0.0..60.0_f32,
    ) {
        let direction = Vec3::from(direction);
        prop_assume!(direction.length() > 0.1 && direction.abs().min_element() > 1e-3);
        // About half the cells of a 5 by 3 by 5 map hold a tile.
        let cells: Vec<(IVec3, u32)> = (0..75)
            .filter(|&index| filled[index as usize])
            .map(|index| (IVec3::new(index % 5, index / 5 % 3, index / 15), 1))
            .collect();
        prop_assume!(!cells.is_empty());
        let axis = if axis_x { TilemapStaggerAxis::X } else { TilemapStaggerAxis::Y };
        let index = if even { TilemapStaggerIndex::Even } else { TilemapStaggerIndex::Odd };
        let mut tilemap = hexagonal(axis, index, &cells);
        let size = Vec3::from(size);
        tilemap.set_cell_size(size.to_script()).unwrap();
        // A side at or past the cell's size along the stagger axis, two
        // cases in three, lays the cells out as bricks: the slanted sides
        // flatten into one plane.
        let along = if axis_x { size.x } else { size.z };
        tilemap.set_hex_side_length(share * along).unwrap();
        walk_matches_the_scan(&tilemap, &cells, Vec3::from(origin), direction, reach)?;
    }
}
