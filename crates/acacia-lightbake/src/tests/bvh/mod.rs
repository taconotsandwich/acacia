use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use glam::{Affine3A, Vec3};

use super::*;
use crate::backend::{CpuBackend, TraceBackend};
use crate::rng::Pcg32;
use crate::scene::{BakeMaterial, BakeScene};

fn random_point(rng: &mut Pcg32, scale: f32) -> Vec3 {
    (Vec3::new(rng.next_f32(), rng.next_f32(), rng.next_f32()) * 2.0 - 1.0) * scale
}

/// `count` random triangles of about a unit across, scattered over a 20 m box.
fn soup(count: usize, seed: u64) -> BakeScene {
    let mut scene = BakeScene::new();
    let material = scene.add_material(BakeMaterial::diffuse(Vec3::splat(0.5))).unwrap();
    let mut rng = Pcg32::new(seed, 0);
    let mut positions = Vec::new();
    for _ in 0..count {
        let center = random_point(&mut rng, 10.0);
        for _ in 0..3 {
            positions.push(center + random_point(&mut rng, 1.0));
        }
    }
    let indices: Vec<u32> = (0..positions.len() as u32).collect();
    scene
        .add_mesh(&positions, &indices, Affine3A::IDENTITY, material)
        .unwrap();
    scene
}

fn random_ray(rng: &mut Pcg32) -> (Ray, f32) {
    let origin = random_point(rng, 14.0);
    let direction = random_point(rng, 1.0).normalize_or(Vec3::X);
    let t_max = if rng.next_f32() < 0.5 {
        f32::INFINITY
    } else {
        rng.next_f32() * 20.0
    };
    (Ray::new(origin.to_script(), direction.to_script()), t_max)
}

fn brute_force_closest(bvh: &Bvh, ray: &Ray, t_max: f32) -> Option<(f32, u32)> {
    bvh.triangles
        .iter()
        .filter_map(|triangle| triangle.intersect(ray, t_max).map(|(t, _, _)| (t, triangle.index)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

#[test]
fn closest_hits_and_occlusion_match_brute_force() {
    let scene = soup(500, 11);
    let bvh = Bvh::build(scene.triangles());
    let mut rng = Pcg32::new(12, 0);
    let mut hit_count = 0;

    for index in 0..4000 {
        let (mut ray, mut t_max) = random_ray(&mut rng);
        if index % 2 == 0 {
            // Every other ray aims at a triangle's centre, so it meets the soup.
            let triangles = scene.triangles();
            let [a, b, c] = triangles[rng.next_u32() as usize % triangles.len()].vertices;
            let direction = ((a + b + c) / 3.0 - ray.origin().to_glam()).normalize_or(Vec3::X);
            ray = Ray::new(ray.origin(), direction.to_script());
            t_max = f32::INFINITY;
        }
        let expected = brute_force_closest(&bvh, &ray, t_max);
        let found = bvh.closest_hit(&ray, t_max);

        assert_eq!(found.map(|hit| (hit.t, hit.triangle)), expected);
        assert_eq!(bvh.occluded(&ray, t_max), expected.is_some());
        if let Some(hit) = found {
            // The hit names the scene's triangle and where on it the ray lands.
            let [a, b, c] = scene.triangles()[hit.triangle as usize].vertices;
            let on_triangle = a + (b - a) * hit.u + (c - a) * hit.v;
            let on_ray = ray.get_point(hit.t);
            assert!(
                on_triangle.abs_diff_eq(on_ray.to_glam(), 1e-3),
                "{on_triangle} against {on_ray}"
            );
            hit_count += 1;
        }
    }

    assert!(hit_count >= 2000, "only {hit_count} rays met the soup");
}

#[test]
fn the_cpu_backend_traces_batches_like_single_rays() {
    let scene = soup(200, 5);
    let backend = CpuBackend::new(&scene);
    let bvh = Bvh::build(scene.triangles());
    let mut rng = Pcg32::new(6, 0);
    let rays: Vec<crate::TraceRay> = (0..300)
        .map(|_| {
            let (ray, t_max) = random_ray(&mut rng);
            crate::TraceRay::new(ray, t_max)
        })
        .collect();
    let mut hits = vec![None; rays.len()];
    let mut occluded = vec![false; rays.len()];

    backend.closest_hits(&rays, &mut hits);
    backend.occluded(&rays, &mut occluded);

    for ((query, hit), blocked) in rays.iter().zip(&hits).zip(&occluded) {
        assert_eq!(*hit, bvh.closest_hit(&query.ray, query.t_max));
        assert_eq!(*blocked, hit.is_some());
    }
}

#[test]
fn identical_triangles_that_no_plane_separates_still_trace() {
    let mut scene = BakeScene::new();
    let material = scene.add_material(BakeMaterial::diffuse(Vec3::ONE)).unwrap();
    let positions = [
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
    ];
    let indices: Vec<u32> = [0, 1, 2].repeat(5000);
    scene
        .add_mesh(&positions, &indices, Affine3A::IDENTITY, material)
        .unwrap();
    let bvh = Bvh::build(scene.triangles());
    let ray = Ray::new(Vector3::new(0.0, 0.0, 3.0), -Vector3::UNIT_Z);

    assert_eq!(bvh.closest_hit(&ray, f32::INFINITY).map(|hit| hit.t), Some(3.0));
    assert!(bvh.occluded(&ray, f32::INFINITY));
    assert!(!bvh.occluded(&ray, 2.5));
}

#[test]
fn an_empty_scene_hits_nothing() {
    let bvh = Bvh::build(&[]);
    let ray = Ray::new(Vector3::ZERO, Vector3::UNIT_X);

    assert_eq!(bvh.closest_hit(&ray, f32::INFINITY), None);
    assert!(!bvh.occluded(&ray, f32::INFINITY));
}
