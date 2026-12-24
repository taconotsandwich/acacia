use super::*;
use acacia_render::RenderPassEvent;
use acacia_render::config::assemble_default_renderers;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};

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
            "acacia::opaque" => RenderPassEvent::Opaques,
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

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for TestFeature {}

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

/// A world-space canvas sits on its node's transform, so one on a node with no
/// transform the view can read is placed nowhere, rather than at the origin
/// with no size.
#[test]
fn a_canvas_on_a_node_with_no_transform_is_placed_nowhere() {
    let mut world = World::new();
    let placement = world.spawn();
    for space in [RenderViewSpace::World3D, RenderViewSpace::World2D] {
        let view = CurrentRenderView::new(None, space, Mat4::IDENTITY, Quat::IDENTITY, None);
        assert_eq!(
            ui_canvas_world_transform(&world, placement, false, &view),
            None,
            "{space:?}"
        );
    }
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
        assert_eq!(ui.requires, vec![PipelineSlot::Color("ldr".into())], "{id}");
    }
}

#[test]
fn ui_features_resolve_identically_at_assembly_regardless_of_plugin_order() {
    fn assemble_case(
        base_features: &[&'static str],
        overlay_target: &'static str,
        ui_first: bool,
    ) -> Vec<(&'static str, Vec<PipelineSlot>)> {
        let mut world = World::new();
        world.insert_resource(AcaciaRenderer::new());
        if ui_first {
            insert_ui_features(&mut world, overlay_target);
            let mut pipeline = world.resource_mut::<AcaciaRenderer>();
            for &id in base_features {
                pipeline.add_feature(Box::new(TestFeature { id }));
            }
        } else {
            let mut pipeline = world.resource_mut::<AcaciaRenderer>();
            for &id in base_features {
                pipeline.add_feature(Box::new(TestFeature { id }));
            }
            insert_ui_features(&mut world, overlay_target);
        }
        assemble_default_renderers(&mut world).unwrap();
        world
            .resource::<AcaciaRenderer>()
            .feature_info()
            .into_iter()
            .map(|feature| (feature.id, feature.requires))
            .collect()
    }

    let forward_3d = assemble_case(&["acacia::opaque", "acacia::composite"], "ldr", false);
    let reversed_3d = assemble_case(&["acacia::opaque", "acacia::composite"], "ldr", true);
    assert_eq!(forward_3d, reversed_3d);
    let expected_3d = vec![PipelineSlot::Color("ldr".into()), PipelineSlot::Depth("depth".into())];
    for id in ["acacia::ui_world_space", "acacia::ui_screen_camera"] {
        let (_, requires) = forward_3d.iter().find(|(entry_id, _)| *entry_id == id).unwrap();
        assert_eq!(requires, &expected_3d, "{id}");
    }

    let forward_2d = assemble_case(
        &["acacia::sprites", "acacia::composite"],
        FRAME_TARGET_GRAPH_OUTPUT,
        false,
    );
    let reversed_2d = assemble_case(
        &["acacia::sprites", "acacia::composite"],
        FRAME_TARGET_GRAPH_OUTPUT,
        true,
    );
    assert_eq!(forward_2d, reversed_2d);
    for id in ["acacia::ui_world_space", "acacia::ui_screen_camera"] {
        let (_, requires) = forward_2d.iter().find(|(entry_id, _)| *entry_id == id).unwrap();
        assert_eq!(requires, &vec![PipelineSlot::Color("ldr".into())], "{id}");
    }
}

#[test]
fn baseline_hook_preserves_live_ldr_and_camera2d_graph_output_targets() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    insert_ui_features(&mut world, "ldr");
    {
        let mut pipeline = world.resource_mut::<AcaciaRenderer>();
        pipeline.add_feature(Box::new(TestFeature { id: "acacia::opaque" }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::composite",
        }));
    }
    let camera2d_chain = pipeline_with(&["acacia::sprites"]);
    world
        .resource_mut::<CameraRenderers>()
        .insert_kind(CameraSourceKind::Camera2D, camera2d_chain);

    assemble_default_renderers(&mut world).unwrap();

    let live = world.resource::<AcaciaRenderer>().feature_info();
    let live_overlay = live.iter().find(|feature| feature.id == "acacia::ui_overlay").unwrap();
    assert_eq!(live_overlay.produces, vec![PipelineSlot::Color("ldr".into())]);
    for id in ["acacia::ui_world_space", "acacia::ui_screen_camera"] {
        let feature = live.iter().find(|entry| entry.id == id).unwrap();
        assert_eq!(
            feature.requires,
            vec![PipelineSlot::Color("ldr".into()), PipelineSlot::Depth("depth".into())],
            "live {id}"
        );
    }

    let camera2d = world
        .resource::<CameraRenderers>()
        .kind_renderer(CameraSourceKind::Camera2D)
        .expect("Camera2D chain exists")
        .feature_info();
    for id in [
        "acacia::ui_world_space",
        "acacia::ui_screen_camera",
        "acacia::ui_overlay",
    ] {
        let feature = camera2d.iter().find(|entry| entry.id == id).unwrap();
        assert_eq!(
            feature.produces,
            vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())],
            "camera2d {id}"
        );
        assert_eq!(
            feature.requires,
            vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())],
            "camera2d {id}"
        );
    }
}
