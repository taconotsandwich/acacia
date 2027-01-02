use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn native_cut_restarts_both_targets_and_preserves_other_cameras() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_cut(&gpu);
    }
}

#[test]
fn portable_cut_restarts_both_targets_and_preserves_other_cameras() {
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check_cut(&gpu);
    }
}

fn check_cut(gpu: &GpuDevice) {
    let registries = [
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("temporal-views-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap());
    for (samples, scale) in [(1, 1.0), (4, 0.5)] {
        let mut temporal = TemporalApp::new(gpu, &shaders, samples, scale);
        let texture = Some(temporal.texture_bits());
        let outputs = |x| {
            let output = |id, viewport, texture| {
                let view = acacia_render::CurrentRenderView::new(
                    Some(Entity::new(id, 1)),
                    acacia_render::RenderViewSpace::World3D,
                    glam::Mat4::from_translation(glam::Vec3::new(x, 0.0, 0.0)),
                    glam::Quat::IDENTITY,
                    None,
                );
                camera_seen_from(id, viewport, texture, Some(view))
            };
            [
                output(1, LEFT, None),
                output(2, RIGHT, None),
                output(1, LEFT, texture),
                output(3, RIGHT, texture),
            ]
        };
        for frame in 1..=3 {
            temporal.render(&outputs(frame as f32));
            assert_eq!(temporal.frame_counts(), showing([frame; 2]));
            assert_eq!(temporal.texture_counts(), showing([frame; 2]));
        }
        temporal
            .app
            .world
            .resource_mut::<acacia_render::ViewHistoryStore>()
            .cut_camera(Entity::new(1, 1));
        let mut cut = outputs(42.0);
        cut.reverse();
        temporal.render(&cut);
        assert_eq!(
            temporal.frame_counts(),
            showing([1, 4]),
            "both camera targets reset independently"
        );
        assert_eq!(
            temporal.texture_counts(),
            showing([1, 4]),
            "the first output cannot consume the second target's cut"
        );
        assert_eq!(
            temporal.pooled_textures_in_use(),
            4,
            "old targets return to the same pool"
        );
        temporal.render(&outputs(43.0));
        assert_eq!(
            temporal.frame_counts(),
            showing([2, 5]),
            "ordinary movement continues history"
        );
        assert_eq!(temporal.texture_counts(), showing([2, 5]));
        temporal
            .app
            .world
            .resource_mut::<acacia_render::ViewHistoryStore>()
            .cut_camera(Entity::new(1, 1));
        temporal.render(&outputs(43.0));
        assert_eq!(
            temporal.frame_counts(),
            showing([1, 6]),
            "cut without movement still restarts"
        );
        assert_eq!(temporal.texture_counts(), showing([1, 6]));
        temporal.render(&[]);
        assert_eq!(temporal.pooled_textures_in_use(), 0);
    }
}
