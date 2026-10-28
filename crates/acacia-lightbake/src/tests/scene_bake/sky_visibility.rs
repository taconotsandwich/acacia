use super::*;
use crate::scene_bake::tests::{closed_box, wall};
use crate::{BakeScene, CpuBackend};

fn visibility(scene: &BakeScene) -> [f32; 4] {
    bake(
        &CpuBackend::new(scene),
        &[Vec3::ZERO],
        4096,
        &crate::BakeControl::default(),
    )
    .unwrap()[0]
}

fn evaluate(sh: [f32; 4], normal: Vec3) -> f32 {
    (sh[0] + sh[1] * normal.x + sh[2] * normal.y + sh[3] * normal.z).clamp(0.0, 1.0)
}

#[test]
fn sky_visibility_is_one_outdoors_and_zero_inside_closed_walls() {
    let mut scene = BakeScene::new();
    assert_eq!(visibility(&scene), [1.0, 0.0, 0.0, 0.0]);
    closed_box(&mut scene, Vec3::ZERO, 2.0, true);
    assert_eq!(visibility(&scene), [0.0; 4]);
}

#[test]
fn sky_visibility_keeps_the_open_direction_and_scales_a_changing_sky() {
    let mut scene = BakeScene::new();
    wall(&mut scene, -1.0, 10000.0, 100.0);
    let sh = visibility(&scene);
    assert!((evaluate(sh, Vec3::Z) - 1.0).abs() < 0.01);
    assert!(evaluate(sh, Vec3::NEG_Z) < 0.01);
    assert!((evaluate(sh, Vec3::X) - 0.5).abs() < 0.01);
    let sky = Vec3::new(2.0, 3.0, 5.0);
    assert!((sky * evaluate(sh, Vec3::X) - sky * 0.5).length() < 0.02);
    scene.environment = sky * 9.0;
    assert_eq!(visibility(&scene), sh);
}
