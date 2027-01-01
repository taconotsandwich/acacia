//! GPU pixel tests for `receive_shadows` in forward and deferred paths:
//! MeshRenderer, SkinnedMeshRenderer, InstancedMeshRenderer, contact shadows,
//! ambient invariance, BillboardRenderer flag independence, and deferred LOD
//! crossfade flag persistence across runtime toggles.

use acacia_core::engine::{ToGlam, ToScript};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use acacia_core::{AssetId, ShadowCastingMode, Vector2};
use acacia_ecs::WorldTransform3D;
use acacia_light3d::DirectionalLight3D;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin, ContactShadowConfig, MaterialStore};
use acacia_mesh::LodLevel;
use acacia_mesh::primitives::cube_mesh;
use acacia_render3d::{
    BillboardRenderer, Camera3D, INSTANCE_FLAG_BILLBOARD, INSTANCE_FLAG_NO_RECEIVE_SHADOWS, InstanceSpace,
    InstanceTable, InstancedMeshRenderer, LodCrossfade, LodIndex, MaterialId, MeshRenderer, ProjectionType,
    lod_screen_size, pack_instance_flags,
};
use glam::{Mat4, Quat, Vec3};

use super::super::super::{NO_EXTRA, SIZE, loaded, pixel, render, world_space_app};
use super::super::{FACE, FORWARD, author, face_view, shadow_occluder, sun, white};
use super::{attach_identity_skin, near, receiver_entity, rgba_at};

#[test]
fn receive_shadows_suppresses_shadow_maps_for_mesh_skinned_and_instanced_in_forward_and_deferred() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [NO_EXTRA, FORWARD] {
        // 1. Rigid MeshRenderer + runtime toggle true -> false -> true + ambient invariance.
        {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
            face_view(&mut app, camera, 120.0);
            sun(&mut app);
            let receiver = receiver_entity(&app);
            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= 128, "mesh lit baseline: {lit:?}");

            shadow_occluder(&mut app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
            let dark = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= dark[1].saturating_add(64),
                "mesh must be shadowed when receive_shadows=true: lit={lit:?}, dark={dark:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(receiver)
                .unwrap()
                .set_receive_shadows(false);
            let unshadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(unshadowed, lit, 4),
                "mesh receive_shadows=false must match unoccluded lit: got {unshadowed:?}, lit {lit:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(receiver)
                .unwrap()
                .set_receive_shadows(true);
            let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(restored, dark, 4),
                "mesh runtime false -> true must restore shadow: got {restored:?}, dark {dark:?}"
            );
        }

        // 2. Ambient / uniform sky is unaffected by receive_shadows=false.
        {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
            app.world.insert_resource(crate::uniform_sky::uniform_sky(&gpu, 0.05));
            face_view(&mut app, camera, 120.0);
            {
                let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                let mut exposure = cam.exposure();
                exposure.ev100 = -4.0;
                cam.set_exposure(exposure);
            }
            let receiver = receiver_entity(&app);
            let ambient_true = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                ambient_true[1] > 16,
                "ambient sky must light receiver: {ambient_true:?}"
            );
            app.world
                .get_component_mut::<MeshRenderer>(receiver)
                .unwrap()
                .set_receive_shadows(false);
            let ambient_false = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert_eq!(
                ambient_false, ambient_true,
                "receive_shadows=false must not alter ambient sky lighting"
            );
        }

        // 3. SkinnedMeshRenderer + runtime toggle true -> false -> true.
        {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
            face_view(&mut app, camera, 120.0);
            sun(&mut app);
            let receiver = receiver_entity(&app);
            attach_identity_skin(&mut app, receiver);
            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= 128, "skinned lit baseline: {lit:?}");

            shadow_occluder(&mut app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
            let dark = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= dark[1].saturating_add(64),
                "skinned receiver must be shadowed: lit={lit:?}, dark={dark:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(receiver)
                .unwrap()
                .set_receive_shadows(false);
            let unshadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(unshadowed, lit, 4),
                "skinned receive_shadows=false must suppress shadow: got {unshadowed:?}, lit {lit:?}"
            );

            app.world
                .get_component_mut::<MeshRenderer>(receiver)
                .unwrap()
                .set_receive_shadows(true);
            let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(restored, dark, 4),
                "skinned runtime false -> true must restore shadow: got {restored:?}, dark {dark:?}"
            );
        }

        // 4. InstancedMeshRenderer + runtime toggle true -> false -> true.
        {
            let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
            face_view(&mut app, camera, 120.0);
            sun(&mut app);
            // Hide the default world_space_app box and place an InstancedMeshRenderer receiver at its exact spot.
            let old_box = receiver_entity(&app);
            app.world.despawn(old_box);

            let mat = MaterialId(AssetId::new());
            app.world.resource_mut::<MaterialStore>().insert(mat, white());
            let mut inst = acacia_render3d::engine::instanced_mesh_renderer_from_handle(loaded(cube_mesh()))
                .with_material(mat.into())
                .unwrap()
                .with_space(InstanceSpace::World)
                .with_shadow_casting_mode(ShadowCastingMode::Off)
                .with_receive_shadows(true);
            inst.set_transforms(&[Mat4::from_scale_rotation_translation(
                Vec3::new(32.0, 32.0, 1.0),
                Quat::IDENTITY,
                Vec3::new(-16.0, 0.0, 10.0),
            )
            .to_script()])
                .unwrap();
            let receiver = app.world.spawn();
            app.world.add_component(receiver, inst);
            app.world.add_component(receiver, WorldTransform3D::default());

            let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(lit[1] >= 128, "instanced lit baseline: {lit:?}");

            shadow_occluder(&mut app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
            let dark = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                lit[1] >= dark[1].saturating_add(64),
                "instanced receiver must be shadowed: lit={lit:?}, dark={dark:?}"
            );

            app.world
                .get_component_mut::<InstancedMeshRenderer>(receiver)
                .unwrap()
                .set_receive_shadows(false);
            let unshadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(unshadowed, lit, 4),
                "instanced receive_shadows=false must suppress shadow: got {unshadowed:?}, lit {lit:?}"
            );

            app.world
                .get_component_mut::<InstancedMeshRenderer>(receiver)
                .unwrap()
                .set_receive_shadows(true);
            let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
            assert!(
                near(restored, dark, 4),
                "instanced runtime false -> true must restore shadow: got {restored:?}, dark {dark:?}"
            );
        }
    }
}

#[test]
fn receive_shadows_suppresses_contact_shadows_in_forward_and_deferred() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [
        acacia_render::RenderingPath::Forward,
        acacia_render::RenderingPath::Deferred,
    ] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
        app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
            contact_shadows: Some(ContactShadowConfig {
                length: 3.0,
                steps: 64,
                thickness: 0.4,
                half_resolution: false,
                ..Default::default()
            }),
            ..Default::default()
        }));
        author(&mut app, path, &[]);
        face_view(&mut app, camera, 4.0);
        let receiver = receiver_entity(&app);
        let light = app.world.spawn();
        app.world.add_component(
            light,
            DirectionalLight3D::default()
                .with_intensity(2.0)
                .unwrap()
                .with_casts_shadows(false)
                .with_contact_shadows(true),
        );
        app.world.add_component(
            light,
            acacia_ecs::Transform3D::identity()
                .with_local_rotation(Quat::from_rotation_y(3.0 * FRAC_PI_4).to_script())
                .to_world(),
        );
        let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(lit[1] >= 128, "path {path:?}: contact lit baseline: {lit:?}");

        shadow_occluder(&mut app, FACE + Vec3::new(-0.8, 0.0, 0.8), 0.8);
        let dark = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            lit[1] >= dark[1].saturating_add(32),
            "path {path:?}: contact shadow must darken receiver: lit={lit:?}, dark={dark:?}"
        );

        app.world
            .get_component_mut::<MeshRenderer>(receiver)
            .unwrap()
            .set_receive_shadows(false);
        let unshadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(unshadowed, lit, 4),
            "path {path:?}: receive_shadows=false must suppress contact shadow: got {unshadowed:?}, lit {lit:?}"
        );

        app.world
            .get_component_mut::<MeshRenderer>(receiver)
            .unwrap()
            .set_receive_shadows(true);
        let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(restored, dark, 4),
            "path {path:?}: runtime false -> true must restore contact shadow: got {restored:?}, dark {dark:?}"
        );
    }
}

#[test]
fn billboard_and_no_receive_shadows_flags_do_not_disturb_each_other() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let center = Vec3::new(0.0, 0.0, 0.0);
    for extra in [NO_EXTRA, FORWARD] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
        // Remove the default box so only the billboard stands in front of the red clear color.
        let old_box = receiver_entity(&app);
        app.world.despawn(old_box);
        {
            let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
            let mut exposure = cam.exposure();
            exposure.ev100 = 0.0;
            cam.set_exposure(exposure);
        }
        // Camera sits along +X looking down -X: an unoriented XY billboard quad
        // is edge-on and invisible (clear red), whereas INSTANCE_FLAG_BILLBOARD
        // rotates the quad normal to +X to fill the center pixel.
        *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position((center + Vec3::new(12.0, 0.0, 0.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(-FRAC_PI_2).to_script())
            .to_world();

        let sun_entity = app.world.spawn();
        app.world.add_component(
            sun_entity,
            DirectionalLight3D::default()
                .with_intensity(2.0)
                .unwrap()
                .with_casts_shadows(true),
        );
        // Travels along (-1, 0, -1), so light comes from (+1, 0, +1) onto the +X-facing billboard.
        app.world.add_component(
            sun_entity,
            acacia_ecs::Transform3D::identity()
                .with_local_rotation(Quat::from_rotation_y(-3.0 * FRAC_PI_4).to_script())
                .to_world(),
        );

        let mat = MaterialId(AssetId::new());
        app.world.resource_mut::<MaterialStore>().insert(mat, white());
        let billboard = app.world.spawn();
        app.world.add_component(
            billboard,
            BillboardRenderer::default()
                .with_material(mat.into())
                .with_size(Vector2::splat(16.0))
                .unwrap(),
        );
        app.world.add_component(
            billboard,
            acacia_ecs::Transform3D::identity()
                .with_local_position(center.to_script())
                .to_world(),
        );

        let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            lit[1] >= 128 && lit[0].abs_diff(lit[1]) <= 4 && lit[1].abs_diff(lit[2]) <= 4,
            "billboard must face camera and be lit white: got {lit:?}"
        );

        shadow_occluder(&mut app, center + Vec3::new(8.0, 0.0, 8.0), 6.0);
        let dark = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            dark[0].abs_diff(dark[1]) <= 4 && dark[1].abs_diff(dark[2]) <= 4,
            "shadowed billboard must still face camera (not red clear): got {dark:?}"
        );
        assert!(
            lit[1] >= dark[1].saturating_add(64),
            "billboard with INSTANCE_FLAG_BILLBOARD alone must receive shadows: lit={lit:?}, dark={dark:?}"
        );

        let slot = app
            .world
            .resource::<InstanceTable>()
            .slot_of(billboard)
            .expect("billboard has an instance table slot");
        let set_billboard_flags = |app: &mut acacia_app::App, low_flags: u32| {
            let mut table = app.world.resource_mut::<InstanceTable>();
            let mut record = *table.record(slot);
            record.flags = pack_instance_flags(low_flags, 0);
            table.write_range(slot, &[record]);
        };

        // Both bits set: camera-facing orientation stays intact AND shadows are suppressed.
        set_billboard_flags(&mut app, INSTANCE_FLAG_BILLBOARD | INSTANCE_FLAG_NO_RECEIVE_SHADOWS);
        let both_bits = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(both_bits, lit, 4),
            "billboard with both flag bits must remain camera-facing and unshadowed: got {both_bits:?}, lit {lit:?}"
        );

        // Clearing bit 1 restores shadows while keeping orientation.
        set_billboard_flags(&mut app, INSTANCE_FLAG_BILLBOARD);
        let restored = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            near(restored, dark, 4),
            "clearing no-receive bit on billboard must restore shadows: got {restored:?}, dark {dark:?}"
        );

        // Sanity check: clearing bit 0 drops billboard orientation so the edge-on quad reveals the red clear.
        set_billboard_flags(&mut app, INSTANCE_FLAG_NO_RECEIVE_SHADOWS);
        let unoriented = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            unoriented[0] >= unoriented[1].saturating_add(64),
            "clearing INSTANCE_FLAG_BILLBOARD must reveal clear red (quad is edge-on): got {unoriented:?}"
        );
    }
}

#[test]
fn deferred_lod_crossfade_keeps_receive_shadows_across_both_levels_and_runtime_toggles() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 120.0);
    sun(&mut app);
    let receiver = receiver_entity(&app);

    // Build a base mesh with one LOD level whose screen_threshold lands right
    // at the receiver's projected screen size, so lod_select_system holds the
    // entity at LodIndex(0) with LodCrossfade(~0.5) inside the hysteresis band.
    let (fov_y, cam_pos) = {
        let cam = app.world.get_component::<Camera3D>(camera).unwrap();
        let fov = match cam.projection_type() {
            ProjectionType::Perspective { .. } => cam.lens().field_of_view,
            _ => unreachable!(),
        };
        let pos = app.world.get_component::<WorldTransform3D>(camera).unwrap().position();
        (fov, pos)
    };
    let wt = *app.world.get_component::<WorldTransform3D>(receiver).unwrap();
    let mut base_mesh = cube_mesh();
    let (center, radius) = acacia_render3d::bounding_sphere(&base_mesh.bounds(), &wt);
    let screen_size = lod_screen_size(radius, (center - cam_pos.to_glam()).length(), fov_y, SIZE as f32);
    let lod1_mesh = cube_mesh();
    acacia_mesh::engine::lods_mut(&mut base_mesh).push(LodLevel {
        mesh: lod1_mesh.clone(),
        screen_threshold: screen_size / SIZE as f32,
        source_vertices: (0..24).collect(),
    });
    let mut filter = acacia_render3d::engine::mesh_filter_from_handle(loaded(base_mesh));
    acacia_render3d::engine::mesh_filter_set_lod_meshes(&mut filter, vec![loaded(lod1_mesh)]);
    app.world.add_component(receiver, filter);

    let lit_frame = render(&mut app, &target, &gpu);
    let fade = app.world.get_component::<LodCrossfade>(receiver).map_or(0.0, |c| c.0);
    let level = app.world.get_component::<LodIndex>(receiver).map_or(0, |l| l.0);
    assert_eq!(level, 0, "receiver must stay on LOD 0 while crossfading into LOD 1");
    assert!(
        (0.2..=0.8).contains(&fade),
        "receiver must be inside the LOD crossfade hysteresis band, got {fade}"
    );
    let (primary_slot, secondary_slot) = {
        let table = app.world.resource::<InstanceTable>();
        (
            table.slot_of(receiver).expect("primary slot"),
            table.crossfade_slot_of(receiver).expect("secondary crossfade slot"),
        )
    };
    let lit = pixel(&lit_frame, SIZE / 2);
    assert!(lit[1] >= 128, "crossfading lit baseline: {lit:?}");

    shadow_occluder(&mut app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
    let dark_frame = render(&mut app, &target, &gpu);
    let dark = pixel(&dark_frame, SIZE / 2);
    assert!(
        lit[1] >= dark[1].saturating_add(64),
        "crossfading receiver must be shadowed when receive_shadows=true: lit={lit:?}, dark={dark:?}"
    );

    // Toggle receive_shadows to false while crossfading: BOTH slots must carry
    // INSTANCE_FLAG_NO_RECEIVE_SHADOWS and every pixel across an 8x8 block
    // (covering both Bayer-dithered LOD levels) must be uniformly unshadowed.
    app.world
        .get_component_mut::<MeshRenderer>(receiver)
        .unwrap()
        .set_receive_shadows(false);
    let unshadowed_frame = render(&mut app, &target, &gpu);
    {
        let table = app.world.resource::<InstanceTable>();
        assert_ne!(
            table.record(primary_slot).flags & INSTANCE_FLAG_NO_RECEIVE_SHADOWS,
            0,
            "primary crossfade slot must carry INSTANCE_FLAG_NO_RECEIVE_SHADOWS"
        );
        assert_ne!(
            table.record(secondary_slot).flags & INSTANCE_FLAG_NO_RECEIVE_SHADOWS,
            0,
            "secondary crossfade slot must carry INSTANCE_FLAG_NO_RECEIVE_SHADOWS"
        );
    }
    for y in (SIZE / 2 - 4)..(SIZE / 2 + 4) {
        for x in (SIZE / 2 - 4)..(SIZE / 2 + 4) {
            let expected = rgba_at(&lit_frame, x, y);
            let actual = rgba_at(&unshadowed_frame, x, y);
            assert!(
                near(actual, expected, 4),
                "deferred LOD crossfade pixel ({x},{y}) kept shadow under receive_shadows=false: \
                 got {actual:?}, lit {expected:?}"
            );
        }
    }

    // Toggle receive_shadows back to true while still crossfading: every pixel
    // across the 8x8 block returns to shadowed.
    app.world
        .get_component_mut::<MeshRenderer>(receiver)
        .unwrap()
        .set_receive_shadows(true);
    let restored_frame = render(&mut app, &target, &gpu);
    {
        let table = app.world.resource::<InstanceTable>();
        assert_eq!(table.record(primary_slot).flags & INSTANCE_FLAG_NO_RECEIVE_SHADOWS, 0);
        assert_eq!(table.record(secondary_slot).flags & INSTANCE_FLAG_NO_RECEIVE_SHADOWS, 0);
    }
    for y in (SIZE / 2 - 4)..(SIZE / 2 + 4) {
        for x in (SIZE / 2 - 4)..(SIZE / 2 + 4) {
            let expected = rgba_at(&dark_frame, x, y);
            let actual = rgba_at(&restored_frame, x, y);
            assert!(
                near(actual, expected, 4),
                "deferred LOD crossfade pixel ({x},{y}) missed restored shadow under receive_shadows=true: \
                 got {actual:?}, dark {expected:?}"
            );
        }
    }
}
