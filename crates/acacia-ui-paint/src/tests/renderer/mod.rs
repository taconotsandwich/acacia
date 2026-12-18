use super::*;
use acacia_render::RenderPassEvent;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_render::graph::RenderGraph;

/// A stand-in for the built-in feature `id`, drawing at its event and order.
struct TestFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(match self.id {
            "acacia::tonemap" => RenderPassEvent::PostProcessing,
            "acacia::sprites" => RenderPassEvent::AfterPostProcessing,
            "acacia::composite" => RenderPassEvent::Composite,
            other => panic!("no stand-in for {other}"),
        })
    }

    fn order(&self) -> i32 {
        match self.id {
            "acacia::tonemap" => 500,
            _ => 0,
        }
    }

    fn name(&self) -> &str {
        self.id
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

fn pipeline_with(ids: &[&'static str]) -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    for id in ids {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }
    pipeline
}

fn feature_ids(pipeline: &AcaciaRenderer) -> Vec<&'static str> {
    pipeline.feature_info().iter().map(|feature| feature.id).collect()
}

#[test]
fn ldr_overlay_inserts_before_composite() {
    let mut pipeline = pipeline_with(&["acacia::tonemap", "acacia::composite"]);

    insert_overlay_feature_into(&mut pipeline, "ldr");

    assert_eq!(
        feature_ids(&pipeline),
        vec!["acacia::tonemap", "acacia::ui_overlay", "acacia::composite"]
    );
}

#[test]
fn graph_output_overlay_inserts_after_composite() {
    let mut pipeline = pipeline_with(&["acacia::sprites", "acacia::composite"]);

    insert_overlay_feature_into(&mut pipeline, FRAME_TARGET_GRAPH_OUTPUT);

    assert_eq!(
        feature_ids(&pipeline),
        vec!["acacia::sprites", "acacia::composite", "acacia::ui_overlay"]
    );
}

#[test]
fn a_second_insert_leaves_the_pipeline_alone() {
    let mut pipeline = pipeline_with(&["acacia::tonemap", "acacia::composite"]);

    insert_overlay_feature_into(&mut pipeline, "ldr");
    insert_overlay_feature_into(&mut pipeline, FRAME_TARGET_GRAPH_OUTPUT);

    assert_eq!(
        feature_ids(&pipeline),
        vec!["acacia::tonemap", "acacia::ui_overlay", "acacia::composite"]
    );
}

#[test]
fn a_world_without_a_pipeline_still_accepts_the_overlay_call() {
    let mut world = World::new();

    insert_ui_features(&mut world, "ldr");

    assert!(world.get_resource::<AcaciaRenderer>().is_none());
}

#[test]
fn a_ui_only_pipeline_accepts_the_imported_frame_target() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    insert_ui_features(&mut world, FRAME_TARGET_GRAPH_OUTPUT);
    let pipeline = world.resource::<AcaciaRenderer>();
    assert_eq!(
        feature_ids(&pipeline),
        vec![
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::ui_overlay"
        ]
    );
    pipeline
        .validate()
        .expect("the frame driver imports the output before UI renders");
}

#[test]
fn a_collected_viewport_is_sanitized_on_the_way_in() {
    let unusable = CameraViewport {
        x: f32::NAN,
        y: 0.0,
        width: 0.5,
        height: 0.5,
    };

    assert_eq!(
        UICameraViewport::from(unusable).as_array(),
        UICameraViewport::FULL.as_array()
    );
}

#[test]
fn an_ordinary_viewport_survives_the_crossing_unchanged() {
    let half = CameraViewport {
        x: 0.25,
        y: 0.5,
        width: 0.5,
        height: 0.25,
    };

    assert_eq!(UICameraViewport::from(half).as_array(), [0.25, 0.5, 0.5, 0.25]);
}

/// Which camera draws into which render texture, for the providers below.
struct DrawnInto(HashMap<Entity, u64>);

impl acacia_ecs::Resource for DrawnInto {}

fn three_cameras(_: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    for index in 1..=3 {
        viewports.insert(Entity::new(index, 1), CameraViewport::FULL);
    }
}

fn drawn_into(world: &World, targets: &mut HashMap<Entity, u64>) {
    targets.extend(world.resource::<DrawnInto>().0.iter());
}

#[test]
fn a_camera_drawing_into_a_render_texture_reports_the_texture_size() {
    use acacia_gpu::{RenderTextureRegistry, TextureFormat};

    let mut world = World::new();
    let mut registry = RenderTextureRegistry::new();
    let live = registry
        .create(64, 32, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture with area is created");
    let gone = registry
        .create(8, 8, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture with area is created");
    assert!(registry.destroy(gone));
    world.insert_resource(registry);
    let (window, texture, destroyed) = (Entity::new(1, 1), Entity::new(2, 1), Entity::new(3, 1));
    world.insert_resource(DrawnInto(HashMap::from([
        (texture, live.value()),
        (destroyed, gone.value()),
    ])));
    let mut providers = CameraViewportProviders::new();
    providers.register_viewport_provider(three_cameras);
    providers.register_target_texture_provider(drawn_into);
    world.insert_resource(providers);

    let mut viewports = HashMap::new();
    collect_ui_camera_viewports(&world, &mut viewports);

    let size = |camera| viewports[&camera].texture_size;
    assert_eq!(size(window), None);
    assert_eq!(size(texture), Some([64, 32]));
    assert_eq!(size(destroyed), Some([0, 0]));
}

#[test]
fn a_world_with_no_camera_registry_reports_no_targets_and_no_viewports() {
    let world = World::new();
    let mut viewports = HashMap::new();
    viewports.insert(Entity::new(0, 1), UICameraViewport::FULL);

    collect_ui_camera_viewports(&world, &mut viewports);

    assert!(viewports.is_empty());
    assert!(!is_ui_camera_target(&world, Entity::new(0, 1)));
}

#[test]
fn a_registered_validator_answers_for_the_ui() {
    fn only_the_first_entity(_world: &World, target: Entity) -> bool {
        target == Entity::new(0, 1)
    }

    let mut world = World::new();
    register_ui_camera_target_validator(&mut world, only_the_first_entity);

    assert!(is_ui_camera_target(&world, Entity::new(0, 1)));
    assert!(!is_ui_camera_target(&world, Entity::new(1, 1)));
}

/// A world-space canvas sits on its node's transform, so one on a node with no
/// transform the view can read is placed nowhere, rather than at the origin
/// with no size.
#[test]
fn a_canvas_on_a_node_with_no_transform_is_placed_nowhere() {
    let mut world = World::new();
    let placement = world.spawn();
    for space in [UIViewSpace::World3D, UIViewSpace::World2D] {
        let view = UIViewProjection {
            space,
            view_projection: Mat4::IDENTITY,
            camera_rotation: Quat::IDENTITY,
        };
        assert_eq!(
            ui_canvas_world_transform(&world, placement, false, &view),
            None,
            "{space:?}"
        );
    }
}

#[test]
fn a_world_with_no_current_view_has_no_view_projection() {
    assert!(current_ui_view_projection(&World::new()).is_none());
}

#[test]
fn the_current_view_crosses_as_the_ui_view_projection() {
    let mut world = World::new();
    world.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World2D,
        Mat4::from_scale(glam::Vec3::splat(2.0)),
        Quat::from_rotation_z(0.5),
        None,
    ));

    let view = current_ui_view_projection(&world).expect("a current view is present");

    assert_eq!(view.space, UIViewSpace::World2D);
    assert_eq!(view.view_projection, Mat4::from_scale(glam::Vec3::splat(2.0)));
    assert_eq!(view.camera_rotation, Quat::from_rotation_z(0.5));
}

#[test]
fn default_2d_ui_pipeline_places_world_text_before_composite_without_scene_depth() {
    let mut world = World::new();
    world.insert_resource(pipeline_with(&["acacia::sprites", "acacia::composite"]));
    insert_ui_features(&mut world, FRAME_TARGET_GRAPH_OUTPUT);
    insert_ui_features(&mut world, FRAME_TARGET_GRAPH_OUTPUT);
    let pipeline = world.resource::<AcaciaRenderer>();
    assert_eq!(
        feature_ids(&pipeline),
        vec![
            "acacia::sprites",
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
    let info = pipeline.feature_info();
    for id in ["acacia::ui_world_space", "acacia::ui_screen_camera"] {
        let ui = info.iter().find(|feature| feature.id == id).unwrap();
        assert_eq!(
            ui.requires,
            vec![acacia_render::feature::PipelineSlot::Color("ldr".into())],
            "{id}"
        );
    }
}
