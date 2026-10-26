use super::*;
use crate::scene_bake::tests::{closed_box, wall};
use crate::CpuBackend;

fn place(scene: &BakeScene, grid: &[Vec3], step: f32) -> Vec<PlacedProbe> {
    place_probes(
        scene,
        &CpuBackend::new(scene),
        grid,
        step,
        &crate::BakeControl::default(),
    )
    .unwrap()
}

fn sample(l0: f32, validity: f32) -> ProbeVolumeSample {
    ProbeVolumeSample {
        l0: Vec3::splat(l0),
        l1: [Vec3::new(l0, 0.0, -l0), Vec3::ZERO, Vec3::ONE],
        validity,
        sky_visibility: [l0, 0.0, -l0, 0.0],
    }
}

#[test]
fn validity_is_the_share_of_rays_that_miss_back_faces() {
    let mut scene = BakeScene::new();
    closed_box(&mut scene, Vec3::ZERO, 0.5, false);
    closed_box(&mut scene, Vec3::new(10.0, 0.0, 0.0), 0.5, true);
    wall(&mut scene, 20.0, 500.0, 0.0);
    // A step this small lets nothing move.
    let grid = [
        Vec3::ZERO,
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 19.9),
        Vec3::new(0.0, 0.0, 30.0),
    ];
    let placed = place(&scene, &grid, 0.1);
    let positions: Vec<Vec3> = placed.iter().map(|probe| probe.position).collect();
    assert_eq!(positions, grid);
    // Inside single-sided walls, inside two-sided ones, behind a wall that
    // fills half the view, and in front of it.
    let validity: Vec<f32> = placed.iter().map(|probe| probe.validity).collect();
    assert_eq!(validity, [0.0, 1.0, 0.5, 1.0]);
}

#[test]
fn a_probe_near_a_back_face_moves_out_through_it() {
    let mut scene = BakeScene::new();
    closed_box(&mut scene, Vec3::ZERO, 0.2, false);
    closed_box(&mut scene, Vec3::new(5.0, 0.0, 0.0), 1.0, false);
    let grid = [Vec3::ZERO, Vec3::new(5.0, 0.0, 0.0)];
    let placed = place(&scene, &grid, 1.0);
    let moved = placed[0];
    assert_eq!(moved.validity, 1.0, "{moved:?}");
    assert!(moved.position.abs().max_element() > 0.2, "{moved:?}");
    assert!(moved.position.length() <= 0.5, "{moved:?}");
    // The big box's walls are further than half a step away.
    assert_eq!(
        placed[1],
        PlacedProbe {
            position: grid[1],
            validity: 0.0,
        }
    );
}

#[test]
fn a_move_that_sees_more_back_faces_is_not_kept() {
    // Through the wall just above the probe lies a closed box.
    let mut scene = BakeScene::new();
    wall(&mut scene, 0.05, 500.0, 0.0);
    closed_box(&mut scene, Vec3::new(0.0, 0.0, 0.15), 0.09, false);
    assert_eq!(
        place(&scene, &[Vec3::ZERO], 1.0),
        [PlacedProbe {
            position: Vec3::ZERO,
            validity: 0.5,
        }]
    );
}

#[test]
fn dilation_fills_invalid_probes_ring_by_ring_from_the_valid_ones() {
    let mut row = [
        sample(4.0, 1.0),
        sample(9.0, 0.0),
        sample(9.0, 0.5),
        sample(9.0, 0.0),
        sample(8.0, MIN_VALIDITY),
    ];
    dilate([5, 1, 1], &mut row);
    assert_eq!(row.map(|probe| probe.l0.x), [4.0, 4.0, 6.0, 8.0, 8.0]);
    assert_eq!(row[2].l1, sample(6.0, 0.0).l1);
    assert_eq!(row[2].sky_visibility, sample(6.0, 0.0).sky_visibility);
    assert_eq!(
        row.map(|probe| probe.validity),
        [1.0, 0.0, 0.5, 0.0, MIN_VALIDITY]
    );

    // Three steps from the only valid probe is too far.
    let mut row = [
        sample(4.0, 1.0),
        sample(0.0, 0.0),
        sample(0.0, 0.0),
        sample(7.0, 0.0),
    ];
    dilate([4, 1, 1], &mut row);
    assert_eq!(row.map(|probe| probe.l0.x), [4.0, 4.0, 4.0, 7.0]);
}

#[test]
fn dilation_weighs_neighbours_by_inverse_square_distance() {
    // A 2x2 layer: probe 1 has valid neighbours one step away on each side
    // and two steps squared away across the diagonal.
    let mut layer = [
        sample(1.0, 1.0),
        sample(0.0, 0.0),
        sample(12.0, 1.0),
        sample(3.0, 1.0),
    ];
    dilate([2, 2, 1], &mut layer);
    assert_eq!(layer[1].l0, Vec3::splat(4.0));
}
