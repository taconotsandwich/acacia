use super::*;
use acacia_ecs::Entity;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::{compiled_pass_names, pass_names};
use acacia_render::{CameraRenderOverrides, CameraSourceKind};
use acacia_render3d::{CameraLens, ProjectionType};

/// A 50 mm lens on the default 24 mm sensor at f/2, focused at 5 m.
fn fifty_millimetre_camera() -> Camera3D {
    let lens = acacia_render3d::CameraLens {
        aperture: 2.0,
        focus_distance: 5.0,
        ..acacia_render3d::CameraLens::default()
    };
    let mut camera = Camera3D::default().with_lens(lens);
    camera.set_focal_length(50.0);
    camera
}

fn update_lens(camera: &mut Camera3D, edit: impl FnOnce(&mut acacia_render3d::CameraLens)) {
    let mut lens = camera.lens();
    edit(&mut lens);
    camera.set_lens(lens);
}

fn near(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() <= expected.abs() * 1e-4
}

#[test]
fn a_camera_draws_no_depth_of_field_unless_camera_render_overrides_enable_it() {
    let mut world = World::new();
    let entity = render_camera(&mut world, fifty_millimetre_camera(), false);
    assert_eq!(current_lens_params(&world, 0.015), None);
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_enabled("acacia::depth_of_field", true);
    world.add_component(entity, overrides);
    assert!(current_lens_params(&world, 0.015).is_some());
    world
        .get_component_mut::<CameraRenderOverrides>(entity)
        .unwrap()
        .clear_feature_enabled("acacia::depth_of_field");
    assert_eq!(current_lens_params(&world, 0.015), None);
}

#[test]
fn the_circle_of_confusion_follows_a_thin_lens() {
    let camera = fifty_millimetre_camera();
    let params = lens_params(&camera, 0.015).unwrap();
    // A point at infinity images as a disc of A f / (S - f) on the sensor,
    // for the aperture diameter A = 50 mm / 2: 0.2525 mm. Its radius over
    // the 24 mm sensor is the circle of confusion the shader reaches far
    // behind the plane in focus.
    let disc = 25.0 * 50.0 / (5000.0 - 50.0);
    assert!(
        near(params.coc_scale, disc / 2.0 / 24.0),
        "coc_scale {}",
        params.coc_scale
    );
    assert_eq!(params.focus_distance, 5.0);
    assert_eq!(params.max_radius, 0.015);
    assert_eq!(
        (params.near, params.far),
        (camera.lens().near_clip, camera.lens().far_clip)
    );

    // Stopping down halves the aperture diameter and so the disc.
    let mut stopped = camera.clone();
    update_lens(&mut stopped, |lens| lens.aperture = 4.0);
    let half = lens_params(&stopped, 0.015).unwrap().coc_scale;
    assert!(near(half, params.coc_scale / 2.0));
}

#[test]
fn a_lens_focused_inside_its_focal_length_blurs_by_a_finite_amount() {
    let mut camera = fifty_millimetre_camera();
    update_lens(&mut camera, |lens| lens.focus_distance = 0.01);
    let params = lens_params(&camera, 0.015).unwrap();
    assert!(params.coc_scale.is_finite() && params.coc_scale > 0.0);
    assert!(params.focus_distance > 0.05);
}

#[test]
fn a_lens_that_cannot_blur_draws_no_depth_of_field() {
    let camera = fifty_millimetre_camera();
    assert_eq!(lens_params(&camera, 0.0), None);
    let mut closed = camera.clone();
    update_lens(&mut closed, |lens| lens.aperture = 0.0);
    assert_eq!(lens_params(&closed, 0.015), None);
    let mut orthographic = camera;
    orthographic.set_projection_type(ProjectionType::Orthographic {
        left: -1.0,
        right: 1.0,
        bottom: -1.0,
        top: 1.0,
    });
    orthographic.set_lens(CameraLens {
        near_clip: 0.1,
        far_clip: 100.0,
        ..orthographic.lens()
    });
    assert_eq!(lens_params(&orthographic, 0.015), None);
}

#[test]
fn an_f_number_that_is_not_positive_and_finite_draws_no_depth_of_field() {
    for aperture in [-2.0, f32::INFINITY, f32::NAN] {
        let mut camera = fifty_millimetre_camera();
        update_lens(&mut camera, |lens| lens.aperture = aperture);
        assert_eq!(lens_params(&camera, 0.015), None, "f/{aperture}");
    }
}

#[test]
fn the_gather_takes_the_shape_of_the_lens_blades() {
    let mut camera = fifty_millimetre_camera();
    update_lens(&mut camera, |lens| {
        lens.blade_count = 6;
        lens.blade_rotation = 30.0;
    });
    let params = lens_params(&camera, 0.015).unwrap();
    assert_eq!(params.blade_count, 6);
    // A highlight's corner turns 30 degrees anticlockwise from straight up,
    // so the gather's turns 30 degrees anticlockwise from straight down: from
    // 90 to 60 degrees in a texture whose y runs down.
    assert!(near(params.blade_angle, 60f32.to_radians()), "{}", params.blade_angle);

    // Half a turn more points the gather's corner the other way.
    update_lens(&mut camera, |lens| lens.blade_rotation = 210.0);
    let params = lens_params(&camera, 0.015).unwrap();
    assert!(near(params.blade_angle, 240f32.to_radians()), "{}", params.blade_angle);

    // A rotation that is not finite leaves the blades unturned.
    update_lens(&mut camera, |lens| lens.blade_rotation = f32::NAN);
    let params = lens_params(&camera, 0.015).unwrap();
    assert!(near(params.blade_angle, 90f32.to_radians()), "{}", params.blade_angle);
}

#[test]
fn a_lens_of_fewer_than_three_blades_blurs_round() {
    let mut camera = fifty_millimetre_camera();
    for blades in [0, 1, 2] {
        update_lens(&mut camera, |lens| lens.blade_count = blades);
        assert_eq!(lens_params(&camera, 0.015).unwrap().blade_count, 0);
    }
    update_lens(&mut camera, |lens| lens.blade_count = 3);
    assert_eq!(lens_params(&camera, 0.015).unwrap().blade_count, 3);
}

fn render_camera(world: &mut World, camera: Camera3D, dof_enabled: bool) -> Entity {
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let entity = world.spawn();
    world.add_component(entity, camera);
    if dof_enabled {
        let mut overrides = CameraRenderOverrides::default();
        overrides.set_feature_enabled("acacia::depth_of_field", true);
        world.add_component(entity, overrides);
    }
    world.insert_resource(CurrentRenderCamera {
        entity: Some(entity),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    entity
}

fn scene_graph(depth: bool) -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("opaque", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
        if depth {
            builder.write_depth(DEPTH, TextureFormat::Depth32Float);
        }
    });
    graph
}

fn draws_depth_of_field(world: &World, depth: bool) -> bool {
    let mut graph = scene_graph(depth);
    acacia_render::engine::run_feature_passes(&AcaciaDepthOfFieldFeature::new(), &mut graph, world);
    let names = pass_names(&graph);
    let drawn = ["dof_setup", "dof_gather", "dof_composite"].map(|name| names.contains(&name));
    assert!(drawn.iter().all(|&d| d == drawn[0]), "passes {names:?}");
    drawn[0]
}

#[test]
fn only_the_views_of_cameras_with_the_effect_blur() {
    let mut world = World::new();
    assert!(!draws_depth_of_field(&world, true));
    render_camera(&mut world, Camera3D::default(), false);
    assert!(!draws_depth_of_field(&world, true));
    render_camera(&mut world, fifty_millimetre_camera(), true);
    assert!(draws_depth_of_field(&world, true));
    // A view with no depth to focus by is left sharp.
    assert!(!draws_depth_of_field(&world, false));
}

#[test]
fn the_blur_lands_in_the_scene_colour_before_tone_mapping() {
    let mut world = World::new();
    render_camera(&mut world, fifty_millimetre_camera(), true);
    let mut graph = scene_graph(true);
    acacia_render::engine::run_feature_passes(&AcaciaDepthOfFieldFeature::new(), &mut graph, &world);
    assert_eq!(graph.scene_color(), "hdr");
    graph.add_pass("tonemap", |builder| {
        builder.read("hdr");
        builder.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.read("ldr");
        builder.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    let order = ["dof_setup", "dof_gather", "dof_composite", "tonemap"]
        .map(|name| names.iter().position(|&compiled| compiled == name));
    assert!(order.iter().all(Option::is_some), "passes {names:?}");
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "passes {names:?}");
}
