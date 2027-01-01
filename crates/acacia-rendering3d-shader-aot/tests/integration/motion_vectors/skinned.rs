use super::*;
use acacia_core::Matrix4x4;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_render3d::{MorphTargetDeltas, MorphTargetSet, MorphTargetSource, MorphWeight, SkinnedMeshRenderer};
use glam::Mat4;
use std::sync::Arc;

/// One morph target lifting every vertex by `0.125` along Y.
struct LiftTarget {
    positions: Vec<[f32; 3]>,
}

impl MorphTargetSource for LiftTarget {
    fn vertex_count(&self) -> u32 {
        self.positions.len() as u32
    }

    fn target_count(&self) -> usize {
        1
    }

    fn target(&self, _index: usize) -> MorphTargetDeltas<'_> {
        MorphTargetDeltas {
            positions: &self.positions,
            normals: &[],
        }
    }
}

fn skin_cube(app: &mut App, entity: Entity) {
    let count = acacia_render3d::engine::mesh_filter_handle(&app.world.get_component::<MeshFilter>(entity).unwrap())
        .get()
        .unwrap()
        .vertex_count();
    let mut skin = SkinnedMeshRenderer::default();
    skin.set_skinning(
        vec![Matrix4x4::IDENTITY],
        acacia_core::SkinInfluences::new(
            vec![1; count],
            vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }; count],
        )
        .unwrap(),
    );
    app.world.add_component(entity, skin);
}

fn assert_motion(image: &[u8], scale: f32, expected: Option<Vec2>) {
    let coordinate = (16.0 * scale) as u32;
    let offset = ((coordinate * SIZE + coordinate) * 4) as usize;
    let pixel = &image[offset..offset + 4];
    assert_eq!(pixel[3], 255, "the output probe must execute");
    assert_eq!(
        pixel[2],
        if expected.is_some() { 255 } else { 0 },
        "deformed surface motion ownership: {pixel:?}"
    );
    if let Some(expected) = expected {
        let got = Vec2::new(f32::from(pixel[0]), f32::from(pixel[1])) / 255.0;
        let want = Vec2::splat(0.5) + expected * scale / 16.0;
        assert!(got.distance(want) < 0.012, "motion {got:?}, expected {want:?}");
    }
}

#[test]
fn skinned_motion_preserves_previous_deformation_for_each_output() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in [(1, 1.0), (4, 1.0), (1, 0.5), (4, 0.5)] {
        let (mut app, target, camera) =
            composed_mixed_app(&gpu, false, &[("motion-vectors-test", TEST_SHADERS)], true, samples);
        look_orthographically(&mut app, camera);
        app.world
            .resource_mut::<acacia_render::RenderTargetSettings>()
            .render_scale = scale;
        let other = app.world.spawn();
        let mut other_camera = app.world.get_component::<Camera3D>(camera).unwrap().clone();
        other_camera.set_priority(other_camera.priority() + 1);
        let other_transform = *app.world.get_component::<WorldTransform3D>(camera).unwrap();
        app.world.add_component(other, other_camera);
        app.world.add_component(other, other_transform);
        install_probe(&mut app, &gpu);
        let other_probe = acacia_shader_test_support::texture(
            &gpu,
            &mut app.world.resource_mut::<TextureStore>(),
            TextureFormat::Rgba8Unorm,
        );
        app.world
            .resource_mut::<MotionProbe>()
            .outputs
            .insert(other, other_probe);
        let moving = spawn_cube(&mut app, unlit_blue(), Vec2::new(4.0, 10.0));
        skin_cube(&mut app, moving);
        let (_, initial) = render_probed(&mut app, &target, &gpu);
        assert_motion(&initial, scale, None);
        {
            let mut skin = app.world.get_component_mut::<SkinnedMeshRenderer>(moving).unwrap();
            let count = skin.influences().vertex_count();
            skin.set_skin_matrices(vec![Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0)).to_script()]);
            let lift = MorphTargetSet::new(Arc::new(LiftTarget {
                positions: vec![[0.0, 0.125, 0.0]; count],
            }));
            acacia_render3d::engine::skinned_mesh_set_morphs(
                &mut skin,
                Arc::new(lift),
                vec![MorphWeight { target: 0, weight: 1.0 }],
            );
        }
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(other).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X * 4.0,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
        let (_, moved) = render_probed(&mut app, &target, &gpu);
        assert_motion(&moved, scale, Some(Vec2::new(4.0, -2.0)));
        let textures = app.world.resource::<TextureStore>();
        let second = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(other_probe).unwrap(),
            SIZE,
            SIZE,
        ));
        drop(textures);
        assert_motion(&second, scale, Some(Vec2::new(0.0, -2.0)));
        let (_, stopped) = render_probed(&mut app, &target, &gpu);
        assert_motion(&stopped, scale, None);

        app.world.set_active(moving, false);
        let (_, hidden) = render_probed(&mut app, &target, &gpu);
        assert_motion(&hidden, scale, None);
        app.world
            .get_component_mut::<SkinnedMeshRenderer>(moving)
            .unwrap()
            .set_skin_matrices(vec![Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)).to_script()]);
        app.world.set_active(moving, true);
        let (_, reappeared) = render_probed(&mut app, &target, &gpu);
        assert_motion(&reappeared, scale, None);
        app.world
            .get_component_mut::<SkinnedMeshRenderer>(moving)
            .unwrap()
            .set_skin_matrices(vec![Mat4::from_translation(Vec3::new(0.75, 0.0, 0.0)).to_script()]);
        let (_, resumed) = render_probed(&mut app, &target, &gpu);
        assert_motion(&resumed, scale, Some(Vec2::new(4.0, 0.0)));
    }
}
