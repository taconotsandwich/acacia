use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use acacia_light3d::PointLight3D;
use acacia_material::PbrMaterial;

/// The grey box of [`world_space_app`], lit by a point light 4 units in front
/// of its middle and drawn through `path` at `samples` samples per pixel by
/// its camera moved to `camera_y`. Returns the pixel at `x` on `row`.
fn point_lit_box(
    gpu: &GpuDevice,
    path: acacia_render::RenderingPath,
    samples: u32,
    camera_y: f32,
    (x, row): (u32, u32),
) -> [u8; 4] {
    let material = PbrMaterial::default()
        .with_base_color(acacia_core::Color::new(0.4, 0.4, 0.4, 1.0))
        .with_metallic(0.0)
        .with_roughness(0.8);
    let (mut app, target, camera, _) = world_space_app(gpu, samples, material, NO_EXTRA);
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        let mut exposure = cam.exposure();
        exposure.ev100 = 0.0;
        cam.set_exposure(exposure).unwrap();
    }
    let mut wt = app.world.get_component_mut::<WorldTransform3D>(camera).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(
        wt.position().to_glam().with_y(camera_y),
        wt.rotation().to_glam(),
        wt.scale().to_glam(),
    );
    acacia_render::config::apply_authored_pipeline(
        &mut app.world,
        &acacia_render::config::AcaciaRendererConfig {
            asset_type: Some("acacia.render.renderer3d".into()),
            rendering_path: Some(acacia_render::engine::rendering_path_authored(path)),
            settings: Default::default(),
            features: Vec::new(),
            drawn_pass_tags: Vec::new(),
        },
    )
    .expect("the camera renderer applies");
    let light = app.world.spawn();
    app.world.register_component::<PointLight3D>("PointLight3D");
    app.world
        .add_component(light, PointLight3D::default().with_range(12.0).unwrap());
    app.world.add_component(
        light,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(-16.0, 0.0, 14.5))
            .to_world(),
    );
    let pixels = render(&mut app, &target, gpu);
    let start = ((row * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

/// Check that the deferred path lights the box at `(x, row)` the way the
/// forward path does, seen from `camera_y`.
fn check_deferred_matches_forward(gpu: &GpuDevice, camera_y: f32, at: (u32, u32)) {
    for samples in [1, 4] {
        let forward = point_lit_box(gpu, acacia_render::RenderingPath::Forward, samples, camera_y, at);
        let deferred = point_lit_box(gpu, acacia_render::RenderingPath::Deferred, samples, camera_y, at);
        assert!(
            forward[0] > 50
                && forward[0].abs_diff(forward[1]) <= 1
                && forward[1].abs_diff(forward[2]) <= 1
                && forward[3] == 255,
            "want a lit grey box in the reference image at {at:?}, got {forward:?}"
        );
        assert!(
            deferred.iter().zip(forward).all(|(got, want)| got.abs_diff(want) <= 3),
            "{samples} samples at {at:?}: got {deferred:?}, want the nearby point light in the forward image {forward:?}"
        );
    }
}

#[test]
fn deferred_lighting_keeps_the_depth_precision_a_nearby_point_light_needs() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    check_deferred_matches_forward(&gpu, 0.0, (24, 32));
}

#[test]
fn deferred_lighting_finds_a_point_light_where_forward_does_above_the_view_centre() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Lowering the camera 24 units lifts the lit middle of the box about 13
    // rows above the view centre, the box face standing a little under two
    // world units to a pixel. Rebuilt upside down, row 19 would stand some 46
    // units below the light, beyond its range, so it is lit only when the
    // deferred pass rebuilds its position the right way up.
    check_deferred_matches_forward(&gpu, -24.0, (24, 19));
}
