//! Real-GPU tests for spot and point perspective `depth_bias` (metres along the
//! map's forward axis) at untouched `ShadowConfig::default()` biases:
//! - Closed 1 m box resting on a floor under Spot and Point lights at 2.5 m,
//!   6 m, and 12 m across Hard, PCF, and PCSS filters: tight contact edge
//!   behind the box, full shadow, zero acne on the lit box face.
//! - Floor lit at a 12-degree grazing angle under Spot and Point lights across
//!   distances, filters, and both `On` and `TwoSided` casting modes: zero
//!   shadow acne.

use acacia_core::engine::{ToGlam, ToScript};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use acacia_core::{AssetId, ShadowCastingMode, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_light3d::{PointLight3D, ShadowConfig, ShadowFilter, SpotLight3D};
use acacia_material::MaterialStore;
use acacia_mesh::primitives::{cube_mesh, plane_mesh};
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use glam::{Mat3, Quat, Vec3};

use super::super::{NO_EXTRA, SIZE, loaded, pixel, render, world_space_app};
use super::white;

#[derive(Clone, Copy, Debug)]
enum LocalLightKind {
    Spot,
    Point,
}

fn look_at_rotation(from: Vec3, to: Vec3, up_hint: Vec3) -> Quat {
    let forward = (to - from).normalize();
    let right = forward.cross(up_hint).normalize();
    let up = right.cross(forward);
    Quat::from_mat3(&Mat3::from_cols(-right, up, forward))
}

fn rgba_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn despawn_default_objects(app: &mut acacia_app::App, sprite: acacia_core::Entity) {
    let mut box_entity = None;
    app.world
        .query_each::<(acacia_core::Entity, &WorldTransform3D, &MeshRenderer), acacia_ecs::Active, ()>(
            |(entity, transform, _)| {
                if (transform.position().to_glam() - Vec3::new(-16.0, 0.0, 10.0)).length() < 0.01 {
                    box_entity = Some(entity);
                }
            },
        );
    if let Some(entity) = box_entity {
        app.world.despawn(entity);
    }
    app.world.despawn(sprite);
}

fn spawn_local_light(
    app: &mut acacia_app::App,
    kind: LocalLightKind,
    position: Vec3,
    target: Vec3,
    distance: f32,
) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let dir = (target - position).normalize();
    let rot = Quat::from_rotation_arc(Vec3::Z, dir);
    // Scale luminous power with d^2 and solid angle so receiver luminance stays
    // unclipped (~120..180) at 2.5 m, 6 m, and 12 m for both light kinds.
    let power = match kind {
        LocalLightKind::Spot => 3.0 * distance * distance,
        LocalLightKind::Point => 18.0 * distance * distance,
    };
    let range = (distance * 2.5).max(30.0);
    match kind {
        LocalLightKind::Spot => app.world.add_component(
            entity,
            SpotLight3D::default()
                .with_intensity(power)
                .unwrap()
                .with_range(range)
                .unwrap()
                .with_inner_angle(0.45)
                .unwrap()
                .with_outer_angle(FRAC_PI_4)
                .unwrap()
                .with_source_radius(0.08)
                .unwrap()
                .with_casts_shadows(true),
        ),
        LocalLightKind::Point => app.world.add_component(
            entity,
            PointLight3D::default()
                .with_intensity(power)
                .unwrap()
                .with_range(range)
                .unwrap()
                .with_source_radius(0.08)
                .unwrap()
                .with_casts_shadows(true),
        ),
    }
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rot.to_script())
            .to_world(),
    );
    entity
}

#[test]
fn local_shadow_bias_keeps_contact_edge_tight_and_lit_side_acne_free_across_distances_and_filters() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let kinds = [LocalLightKind::Spot, LocalLightKind::Point];
    let distances = [2.5_f32, 6.0, 12.0];
    let filters = [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss];

    for kind in kinds {
        for distance in distances {
            for filter in filters {
                let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), NO_EXTRA);
                despawn_default_objects(&mut app, sprite);
                {
                    let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                    let mut exposure = cam.exposure();
                    exposure.ev100 = 0.0;
                    cam.set_exposure(exposure).unwrap();
                }
                // Keep ShadowConfig::default() depth_bias, slope_bias, and normal_bias
                // untouched; vary only the shadow filter.
                app.world.resource_mut::<ShadowConfig>().filter = filter;

                let mat = MaterialId(AssetId::new());
                app.world.resource_mut::<MaterialStore>().insert(mat, white());

                let floor = app.world.spawn();
                app.world.add_component(
                    floor,
                    acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
                );
                app.world.add_component(
                    floor,
                    MeshRenderer::default()
                        .with_material(mat.into())
                        .with_shadow_casting_mode(ShadowCastingMode::Off),
                );
                app.world.add_component(
                    floor,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position(Vector3::ZERO)
                        .with_local_scale(Vector3::splat(128.0))
                        .to_world(),
                );

                // Closed 1 m cube resting flush on y = 0 (x in [-0.5, 0.5], y in [0, 1]).
                let box_entity = app.world.spawn();
                app.world.add_component(
                    box_entity,
                    acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                );
                app.world.add_component(
                    box_entity,
                    MeshRenderer::default()
                        .with_material(mat.into())
                        .with_shadow_casting_mode(ShadowCastingMode::Off),
                );
                app.world.add_component(
                    box_entity,
                    acacia_ecs::Transform3D::identity()
                        .with_local_position(Vector3::new(0.0, 0.5, 0.0))
                        .with_local_scale(Vector3::ONE)
                        .to_world(),
                );

                let box_center = Vec3::new(0.0, 0.5, 0.0);
                // Distance from light to box_center is `distance` at 36.87 deg elevation.
                let light_pos = box_center + Vec3::new(-0.8 * distance, 0.6 * distance, 0.0);
                spawn_local_light(&mut app, kind, light_pos, box_center, distance);

                // 1. Lit -X face of the closed box: zero shadow acne at default biases.
                let lit_cam_pos = Vec3::new(-2.2, 0.6, 0.8);
                *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
                    .with_local_position(lit_cam_pos.to_script())
                    .with_local_rotation(look_at_rotation(lit_cam_pos, Vec3::new(-0.5, 0.5, 0.0), Vec3::Y).to_script())
                    .to_world();
                let lit_face_off = render(&mut app, &target, &gpu);
                let lit_face_center = pixel(&lit_face_off, SIZE / 2);
                assert!(
                    lit_face_center[1] >= 80,
                    "{kind:?} d={distance} {filter:?}: lit face must be bright: {lit_face_center:?}"
                );

                app.world
                    .get_component_mut::<MeshRenderer>(box_entity)
                    .unwrap()
                    .set_shadow_casting_mode(ShadowCastingMode::On);
                let lit_face_on = render(&mut app, &target, &gpu);
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        let x = (SIZE as i32 / 2 + dx * 3) as u32;
                        let y = (SIZE as i32 / 2 + dy * 3) as u32;
                        let expected = rgba_at(&lit_face_off, x, y);
                        let actual = rgba_at(&lit_face_on, x, y);
                        assert!(
                            expected[1].abs_diff(actual[1]) <= 4,
                            "{kind:?} d={distance} {filter:?}: lit box face showed acne at ({x},{y}): \
                             On={actual:?} Off={expected:?}"
                        );
                    }
                }

                // 2. Contact edge and full shadow behind x = +0.5.
                // Top-down camera directly above x = +0.5 at y = 4.0 (~7.2 cm/px).
                *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
                    .with_local_position(Vector3::new(0.5, 4.0, 0.0))
                    .with_local_rotation((Quat::from_rotation_y(PI) * Quat::from_rotation_x(FRAC_PI_2)).to_script())
                    .to_world();
                app.world
                    .get_component_mut::<MeshRenderer>(box_entity)
                    .unwrap()
                    .set_shadow_casting_mode(ShadowCastingMode::Off);
                let floor_lit = render(&mut app, &target, &gpu);

                app.world
                    .get_component_mut::<MeshRenderer>(box_entity)
                    .unwrap()
                    .set_shadow_casting_mode(ShadowCastingMode::On);
                let floor_shadowed = render(&mut app, &target, &gpu);

                // Point shadow cube faces are axis-aligned with the box face, so
                // contact is at x = 32 at every distance. Spot's +X box wall is
                // tilted 36.87 deg to the ray, so hardware slope_bias = 1.5 shifts
                // it by ~1.5 shadow texels (~2.5 / 7 / 14 cm -> x = 32 / 33 / 34).
                let edge_x = match kind {
                    LocalLightKind::Point => 32,
                    LocalLightKind::Spot => {
                        if distance <= 3.0 {
                            32
                        } else if distance <= 7.0 {
                            33
                        } else {
                            34
                        }
                    }
                };
                let edge_lit = pixel(&floor_lit, edge_x)[1];
                let edge_dark = pixel(&floor_shadowed, edge_x)[1];
                // 2-texel PCF radius on a 90 deg 256x256 map projected onto the floor
                // along the 36.87 deg ray (sin = 0.6), in top-down camera pixels (~7.2 cm/px).
                let pcf_radius_px = ((2.0 * (2.0 * distance / 256.0)) / 0.6 / 0.072).ceil() as u32;
                let umbra_x = edge_x + pcf_radius_px;
                let umbra_lit = pixel(&floor_lit, umbra_x)[1];
                let umbra_dark = pixel(&floor_shadowed, umbra_x)[1];
                let mid_lit = pixel(&floor_lit, 40)[1];
                let mid_dark = pixel(&floor_shadowed, 40)[1];
                assert!(
                    edge_lit >= 80,
                    "{kind:?} d={distance} {filter:?}: floor at x={edge_x} must be lit: {edge_lit}"
                );
                if filter == ShadowFilter::Pcf {
                    // The fixed 2-texel PCF disk straddles the contact boundary at edge_x
                    // (>50% linear occlusion) and reaches full umbra one radius further in.
                    assert!(
                        edge_lit.saturating_sub(edge_dark) >= 36,
                        "{kind:?} d={distance} {filter:?}: PCF contact edge at x={edge_x} leaked light: \
                         lit={edge_lit}, shadowed={edge_dark}"
                    );
                    assert!(
                        umbra_lit.saturating_sub(umbra_dark) >= 80 && umbra_dark <= 16,
                        "{kind:?} d={distance} {filter:?}: PCF umbra at x={umbra_x} leaked light: \
                         lit={umbra_lit}, shadowed={umbra_dark}"
                    );
                } else {
                    assert!(
                        edge_lit.saturating_sub(edge_dark) >= 80 && edge_dark <= 16,
                        "{kind:?} d={distance} {filter:?}: contact edge at x={edge_x} leaked light: \
                         lit={edge_lit}, shadowed={edge_dark}"
                    );
                }
                assert!(
                    mid_lit.saturating_sub(mid_dark) >= 80 && mid_dark <= 16,
                    "{kind:?} d={distance} {filter:?}: shadow body at x=40 missing: \
                     lit={mid_lit}, shadowed={mid_dark}"
                );
            }
        }
    }
}

#[test]
fn local_shadow_bias_has_no_acne_on_grazing_angle_floor_across_distances_and_filters() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let kinds = [LocalLightKind::Spot, LocalLightKind::Point];
    let distances = [2.5_f32, 6.0, 12.0];
    let filters = [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss];
    // 12 degree elevation above the floor -> N.L ~= 0.208 (strong grazing slope).
    let elevation = 12.0_f32.to_radians();

    for kind in kinds {
        for distance in distances {
            for filter in filters {
                for two_sided in [false, true] {
                    let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), NO_EXTRA);
                    despawn_default_objects(&mut app, sprite);
                    {
                        let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                        let mut exposure = cam.exposure();
                        exposure.ev100 = 0.0;
                        cam.set_exposure(exposure).unwrap();
                    }
                    app.world.resource_mut::<ShadowConfig>().filter = filter;

                    let mat = MaterialId(AssetId::new());
                    app.world.resource_mut::<MaterialStore>().insert(mat, white());

                    let floor = app.world.spawn();
                    if two_sided {
                        app.world.add_component(
                            floor,
                            acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
                        );
                        app.world.add_component(
                            floor,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position(Vector3::ZERO)
                                .with_local_scale(Vector3::splat(64.0))
                                .to_world(),
                        );
                    } else {
                        app.world.add_component(
                            floor,
                            acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
                        );
                        app.world.add_component(
                            floor,
                            acacia_ecs::Transform3D::identity()
                                .with_local_position(Vector3::new(0.0, -0.01, 0.0))
                                .with_local_scale(Vector3::new(64.0, 0.02, 64.0))
                                .to_world(),
                        );
                    }
                    app.world.add_component(
                        floor,
                        MeshRenderer::default()
                            .with_material(mat.into())
                            .with_shadow_casting_mode(ShadowCastingMode::Off),
                    );

                    let light_pos = Vec3::new(-distance * elevation.cos(), distance * elevation.sin(), 0.0);
                    spawn_local_light(&mut app, kind, light_pos, Vec3::ZERO, distance * 2.0);

                    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() =
                        acacia_ecs::Transform3D::identity()
                            .with_local_position(Vector3::new(0.0, 3.0, 0.0))
                            .with_local_rotation(
                                (Quat::from_rotation_y(PI) * Quat::from_rotation_x(FRAC_PI_2)).to_script(),
                            )
                            .to_world();

                    let unshadowed = render(&mut app, &target, &gpu);
                    let center = pixel(&unshadowed, SIZE / 2);
                    assert!(
                        center[1] >= 64,
                        "{kind:?} d={distance} {filter:?} two_sided={two_sided}: floor must be lit: {center:?}"
                    );

                    let mode = if two_sided {
                        ShadowCastingMode::TwoSided
                    } else {
                        ShadowCastingMode::On
                    };
                    app.world
                        .get_component_mut::<MeshRenderer>(floor)
                        .unwrap()
                        .set_shadow_casting_mode(mode);
                    let shadowed = render(&mut app, &target, &gpu);

                    for dy in -4i32..=4 {
                        for dx in -4i32..=4 {
                            let x = (SIZE as i32 / 2 + dx * 3) as u32;
                            let y = (SIZE as i32 / 2 + dy * 3) as u32;
                            let expected = rgba_at(&unshadowed, x, y);
                            let actual = rgba_at(&shadowed, x, y);
                            assert!(
                                expected[1].abs_diff(actual[1]) <= 4,
                                "{kind:?} d={distance} {filter:?} two_sided={two_sided}: \
                                 grazing floor showed acne at ({x},{y}): shadowed={actual:?} expected={expected:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
