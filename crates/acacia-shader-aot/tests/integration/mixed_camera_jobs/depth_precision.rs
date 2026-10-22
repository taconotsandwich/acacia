use super::*;
use acacia_light3d::PointLight3D;
use acacia_material::PbrMaterial;

fn point_lit_box(gpu: &GpuDevice, path: i64, samples: u32) -> [u8; 4] {
    let material = PbrMaterial {
        base_color: [0.4, 0.4, 0.4, 1.0],
        metallic: 0.0,
        roughness: 0.8,
        ..Default::default()
    };
    let (mut app, target, camera, _) = world_space_app(gpu, samples, material, NO_EXTRA);
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .exposure
        .ev100 = 0.0;
    acacia_render::config::apply_authored_pipeline(
        &mut app.world,
        &acacia_render::config::PipelineConfig {
            asset_type: Some("AcaciaRendererAsset3D".into()),
            rendering_path: Some(path),
            isometric_angle: None,
            features: Vec::new(),
        },
    )
    .expect("the camera renderer applies");
    let light = app.world.spawn();
    app.world.register_component::<PointLight3D>("PointLight3D");
    app.world.add_component(
        light,
        PointLight3D {
            range: 12.0,
            ..Default::default()
        },
    );
    app.world.add_component(
        light,
        GlobalTransform3D {
            position: Vec3::new(-16.0, 0.0, 14.5),
            ..Default::default()
        },
    );
    pixel(&render(&mut app, &target, gpu), 24)
}

#[test]
fn deferred_lighting_keeps_the_depth_precision_a_nearby_point_light_needs() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        let forward = point_lit_box(&gpu, 0, samples);
        let deferred = point_lit_box(&gpu, 2, samples);
        assert!(
            forward[0] > 50
                && forward[0].abs_diff(forward[1]) <= 1
                && forward[1].abs_diff(forward[2]) <= 1
                && forward[3] == 255,
            "want a lit grey box in the reference image, got {forward:?}"
        );
        assert!(deferred.iter().zip(forward).all(|(got, want)| got.abs_diff(want) <= 3),
            "{samples} samples: got {deferred:?}, want the nearby point light in the forward image {forward:?}");
    }
}
