//! Real-GPU pixel tests for point-light mirrored cube-face winding (`FrontFace::Cw`):
//! - Spot and point front-facing plane culling under `On` vs `TwoSided`
//! - Point-light plane culling across all three cube-face axes (X, Y, Z) on both
//!   multiview and single-layer `PointFace` paths
//! - Closed box resting on a floor at default `ShadowConfig` biases: lit side shows
//!   no shadow acne, full shadow behind the box, and no light leak at the contact edge.

use acacia_core::engine::ToScript;
use std::f32::consts::{FRAC_PI_2, PI};

use acacia_core::{AssetId, ShadowCastingMode, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_light3d::PointLight3D;
use acacia_material::MaterialStore;
use acacia_mesh::primitives::{cube_mesh, plane_mesh};
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use glam::{Mat3, Quat, Vec3};

use super::super::super::{NO_EXTRA, SIZE, loaded, pixel, render, world_space_app};
use super::super::{FACE, face_view, white};
use super::{near, receiver_entity, rgba_at, spawn_plane_caster};

fn look_at_rotation(from: Vec3, to: Vec3, up_hint: Vec3) -> Quat {
    let forward = (to - from).normalize();
    let right = forward.cross(up_hint).normalize();
    let up = right.cross(forward);
    Quat::from_mat3(&Mat3::from_cols(-right, up, forward))
}

#[test]
fn two_sided_front_facing_plane_casts_into_spot_and_point_shadow_maps() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let toward_light = Vec3::new(-1.0, 0.0, 1.0).normalize();
    let front_facing_light = Quat::from_rotation_arc(Vec3::Y, toward_light);

    for spot in [false, true] {
        for layered in [false, true] {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
            face_view(&mut app, camera, 12.0);
            super::super::occlusion::local_shadow_scene(&mut app, spot, false, layered, 0.0);
            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= 128, "spot={spot} layered={layered}: lit={lit:?}");

            let caster = spawn_plane_caster(
                &mut app,
                FACE + Vec3::new(-4.0, 0.0, 4.0),
                front_facing_light,
                6.0,
                ShadowCastingMode::On,
            );
            let front_on = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(front_on, lit, 4),
                "spot={spot} layered={layered}: front-facing plane under On must not shadow: {front_on:?} vs {lit:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(caster)
                .unwrap()
                .set_shadow_casting_mode(ShadowCastingMode::TwoSided);
            let front_two_sided = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1].saturating_sub(front_two_sided[1]) >= 64,
                "spot={spot} layered={layered}: front-facing plane under TwoSided must shadow: \
                 {front_two_sided:?} vs {lit:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(caster)
                .unwrap()
                .set_shadow_casting_mode(ShadowCastingMode::On);
            let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(restored, lit, 4),
                "spot={spot} layered={layered}: runtime TwoSided -> On must restore lit: {restored:?} vs {lit:?}"
            );
        }
    }
}

#[test]
fn point_light_mirrored_winding_across_all_axes_and_paths() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // One point-cube face per axis: light sits at origin + 8 * normal so the
    // light ray travels along -normal, hitting -X (face 1), -Y (face 3), and
    // -Z (face 5) across both multiview and single-layer PointFace paths.
    let axes = [
        ("X", Vec3::X, Vec3::Z, Vec3::Y),
        ("Y", Vec3::Y, Vec3::X, Vec3::NEG_Z),
        ("Z", Vec3::Z, Vec3::X, Vec3::Y),
    ];
    for layered in [false, true] {
        for &(label, normal, side, up_hint) in &axes {
            let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), NO_EXTRA);
            let old_box = receiver_entity(&app);
            app.world.despawn(old_box);
            app.world.despawn(sprite);
            {
                let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                let mut exposure = cam.exposure();
                exposure.ev100 = 0.0;
                cam.set_exposure(exposure).unwrap();
            }
            let origin = Vec3::ZERO;
            let cam_pos = origin + normal * 10.0 + side * 8.0;
            *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
                .with_local_position(cam_pos.to_script())
                .with_local_rotation(look_at_rotation(cam_pos, origin, up_hint).to_script())
                .to_world();

            let mat = MaterialId(AssetId::new());
            app.world.resource_mut::<MaterialStore>().insert(mat, white());
            let receiver = app.world.spawn();
            app.world.add_component(
                receiver,
                acacia_render3d::engine::mesh_filter_from_handle(loaded(plane_mesh())),
            );
            app.world.add_component(
                receiver,
                MeshRenderer::default()
                    .with_material(mat.into())
                    .with_shadow_casting_mode(ShadowCastingMode::Off),
            );
            app.world.add_component(
                receiver,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(origin.to_script())
                    .with_local_rotation(Quat::from_rotation_arc(Vec3::Y, normal).to_script())
                    .with_local_scale(Vector3::splat(32.0))
                    .to_world(),
            );

            let light = app.world.spawn();
            app.world.add_component(
                light,
                PointLight3D::default()
                    .with_intensity(2000.0)
                    .unwrap()
                    .with_range(30.0)
                    .unwrap()
                    .with_casts_shadows(true),
            );
            app.world.add_component(
                light,
                acacia_ecs::Transform3D::identity()
                    .with_local_position((origin + normal * 8.0).to_script())
                    .to_world(),
            );
            if layered {
                app.world
                    .resource_mut::<acacia_material::shadow_feature::ShadowDepthPipelineRes>()
                    .point_cube_pipeline = None;
            }

            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= 128, "axis={label} layered={layered}: lit={lit:?}");

            // Plane halfway between light and receiver, off the camera ray.
            let front_rot = Quat::from_rotation_arc(Vec3::Y, normal);
            let back_rot = Quat::from_rotation_arc(Vec3::Y, -normal);
            let caster = spawn_plane_caster(&mut app, origin + normal * 4.0, front_rot, 3.0, ShadowCastingMode::On);
            let front_on = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(front_on, lit, 4),
                "axis={label} layered={layered}: front-facing plane under On must not shadow: {front_on:?} vs {lit:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(caster)
                .unwrap()
                .set_shadow_casting_mode(ShadowCastingMode::TwoSided);
            let front_two_sided = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1].saturating_sub(front_two_sided[1]) >= 64,
                "axis={label} layered={layered}: front-facing plane under TwoSided must shadow: \
                 {front_two_sided:?} vs {lit:?}"
            );

            *app.world.get_component_mut::<WorldTransform3D>(caster).unwrap() = acacia_ecs::Transform3D::identity()
                .with_local_position((origin + normal * 4.0).to_script())
                .with_local_rotation(back_rot.to_script())
                .with_local_scale(Vector3::splat(3.0))
                .to_world();
            app.world
                .get_component_mut::<MeshRenderer>(caster)
                .unwrap()
                .set_shadow_casting_mode(ShadowCastingMode::On);
            let back_on = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= back_on[1].saturating_add(64),
                "axis={label} layered={layered}: back-facing plane under On must shadow: {back_on:?} vs {lit:?}"
            );
        }
    }
}

#[test]
fn point_light_closed_box_casts_full_shadow_without_acne_or_contact_leak_at_default_bias() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for layered in [false, true] {
        let (mut app, target, camera, sprite) = world_space_app(&gpu, 1, white(), NO_EXTRA);
        let old_box = receiver_entity(&app);
        app.world.despawn(old_box);
        app.world.despawn(sprite);
        {
            let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
            let mut exposure = cam.exposure();
            exposure.ev100 = 0.0;
            cam.set_exposure(exposure).unwrap();
        }
        // Keep ShadowConfig::default() biases untouched for Part 1 (default-bias
        // lit-side acne check and full-shadow check).
        let mat = MaterialId(AssetId::new());
        app.world.resource_mut::<MaterialStore>().insert(mat, white());

        // Floor at y = 0, closed 1x1x1 cube resting flush on y = 0 (x in [-0.5, 0.5], y in [0, 1]).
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
                .with_local_scale(Vector3::splat(32.0))
                .to_world(),
        );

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

        let light = app.world.spawn();
        app.world.add_component(
            light,
            PointLight3D::default()
                .with_intensity(180.0)
                .unwrap()
                .with_range(15.0)
                .unwrap()
                .with_casts_shadows(true),
        );
        app.world.add_component(
            light,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(-2.0, 1.5, 0.0))
                .to_world(),
        );
        if layered {
            app.world
                .resource_mut::<acacia_material::shadow_feature::ShadowDepthPipelineRes>()
                .point_cube_pipeline = None;
        }

        // 1. Lit side of the closed box at untouched ShadowConfig::default() biases:
        //    camera views the -X face facing the point light; zero shadow acne.
        let lit_cam_pos = Vec3::new(-2.2, 0.6, 0.8);
        *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position(lit_cam_pos.to_script())
            .with_local_rotation(look_at_rotation(lit_cam_pos, Vec3::new(-0.5, 0.5, 0.0), Vec3::Y).to_script())
            .to_world();
        let lit_side_off = render(&mut app, &target, &gpu);
        let lit_side_center = pixel(&lit_side_off, SIZE / 2);
        assert!(
            lit_side_center[1] >= 128,
            "layered={layered}: box lit -X face must be lit: {lit_side_center:?}"
        );

        app.world
            .get_component_mut::<MeshRenderer>(box_entity)
            .unwrap()
            .set_shadow_casting_mode(ShadowCastingMode::On);
        let lit_side_on = render(&mut app, &target, &gpu);
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let x = (SIZE as i32 / 2 + dx * 3) as u32;
                let y = (SIZE as i32 / 2 + dy * 3) as u32;
                let expected = rgba_at(&lit_side_off, x, y);
                let actual = rgba_at(&lit_side_on, x, y);
                assert!(
                    near(actual, expected, 4),
                    "layered={layered}: lit box face showed acne at ({x},{y}): On={actual:?}, Off={expected:?}"
                );
            }
        }

        // 2. Full shadow and tight contact edge at untouched ShadowConfig::default()
        //    biases (depth_bias = 0.005 m, slope_bias = 1.5, normal_bias = 0.02 m).
        //    Top-down camera directly above contact edge x = +0.5 (forward = -Y,
        //    up = -Z, right = +X) so pixel x = 32 sits right against x = +0.5.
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

        for x in 32..=48 {
            let lit_px = pixel(&floor_lit, x);
            let dark_px = pixel(&floor_shadowed, x);
            assert!(lit_px[1] >= 80, "layered={layered}: floor at x={x} lit={lit_px:?}");
            let min_drop = if x == 32 { 48 } else { 64 };
            assert!(
                lit_px[1].saturating_sub(dark_px[1]) >= min_drop,
                "layered={layered}: contact edge / shadow at x={x} (32=contact edge) leaked light at default bias: \
                 lit={lit_px:?}, shadowed={dark_px:?}"
            );
        }
    }
}
