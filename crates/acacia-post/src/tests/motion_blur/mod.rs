use super::*;
use acacia_gpu::{GpuTextureId, TexturePool};
use acacia_render::camera::RenderViewSpace;
use acacia_render::debug::{compiled_pass_names, pass_names, to_dot};
use acacia_render::motion::MOTION_FORMAT;
use acacia_render::reactive::REACTIVE_FORMAT;
use acacia_render::{
    CameraRenderOverrides, CameraSourceKind, FrameTargetKind, ViewHistoryStore, ViewKey, ViewShape, ViewTarget,
};
use glam::{Mat4, Quat};

#[test]
fn the_feature_names_and_describes_motion_blur() {
    let feature = AcaciaMotionBlurFeature::new();
    assert_eq!(feature.id(), "acacia::motion_blur");
    assert_eq!(feature.name(), "Motion Blur");
    assert!(
        feature.description().to_lowercase().contains("motion blur"),
        "{:?}",
        feature.description()
    );
}

#[test]
fn motion_blur_reads_depth_motion_and_reactive_except_in_neighbour_pass() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let camera = world.spawn();
    world.add_component(camera, Camera3D::default());
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_enabled("acacia::motion_blur", true);
    world.add_component(camera, overrides);
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(CurrentRenderView::new(
        Some(camera),
        RenderViewSpace::World3D,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));

    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let key = ViewKey {
        camera: Some(camera),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    };
    let shape = ViewShape {
        render_size: (64, 64),
        output_size: (64, 64),
        renderer: None,
    };
    store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    store.end_frame(&mut pool);
    let history = store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    assert!(history.is_valid());
    world.insert_resource(history);

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth(DEPTH, TextureFormat::Depth32Float);
        b.write_color(MOTION, MOTION_FORMAT);
        b.write_color(REACTIVE, REACTIVE_FORMAT);
    });
    acacia_render::engine::run_feature_passes(&AcaciaMotionBlurFeature::new(), &mut graph, &world);

    assert_eq!(pass_names(&graph), ["scene", TILES, NEIGHBOURS, COLOR]);
    assert_eq!(graph.scene_color(), COLOR);

    let dot = to_dot(&graph);
    for pass in ["p1", "p3"] {
        for input in [DEPTH, MOTION, REACTIVE] {
            assert!(
                dot.contains(&format!("p0 -> {pass} [label=\"{input}\"];")),
                "expected {pass} to read {input} in:\n{dot}"
            );
        }
    }
    for input in [DEPTH, MOTION, REACTIVE] {
        assert!(
            !dot.contains(&format!("-> p2 [label=\"{input}\"];")),
            "neighbour pass p2 must not read {input} in:\n{dot}"
        );
    }
    assert!(dot.contains(&format!("p1 -> p2 [label=\"{TILES}\"];")), "{dot}");
    assert!(dot.contains(&format!("p2 -> p3 [label=\"{NEIGHBOURS}\"];")), "{dot}");

    graph.add_pass("tonemap", |b| {
        b.read_scene_color();
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("motion blur graph should compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        ["scene", TILES, NEIGHBOURS, COLOR, "tonemap", "composite"]
    );
}
