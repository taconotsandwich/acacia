use std::sync::Mutex;

use super::*;
use crate::{AcaciaRenderFeature, PipelineSlot, SCENE_COLOR_GRAPH_TEXTURE};

type BuiltFeature = (&'static str, (u32, u32), bool);

#[derive(Default)]
struct Built(Mutex<Vec<BuiltFeature>>);

impl Resource for Built {}

struct CaptureFeature {
    id: &'static str,
    input: Option<&'static str>,
    output: &'static str,
    in_capture: bool,
}

impl AcaciaRenderFeature for CaptureFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn in_capture(&self) -> bool {
        self.in_capture
    }
    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let (_, _, width, height) = graph.viewport_rect();
            world.resource::<Built>().0.lock().unwrap().push((
                self.id,
                (width, height),
                world.resource::<CurrentRenderCameraOutput>().capture,
            ));
            graph.add_pass(self.id, |builder| {
                if let Some(input) = self.input.filter(|input| *input != "light_buffer") {
                    builder.read(input);
                }
                if self.output == crate::FRAME_TARGET_GRAPH_OUTPUT {
                    builder.write_to(self.output);
                } else {
                    builder.write_color(self.output, acacia_rhi::TextureFormat::Rgba16Float);
                }
            });
        });
    }
}

impl crate::engine::NativeRenderFeature for CaptureFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        self.input
            .map(|name| {
                vec![if name == "light_buffer" {
                    PipelineSlot::Buffer(name.into())
                } else {
                    PipelineSlot::Color(name.into())
                }]
            })
            .unwrap_or_default()
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.output.into())]
    }
}

#[test]
fn captures_keep_the_scene_at_native_size_without_post_or_its_dependants() {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    for (id, input, output, in_capture) in [
        ("scene", Some("light_buffer"), SCENE_COLOR_GRAPH_TEXTURE, true),
        ("post", Some(SCENE_COLOR_GRAPH_TEXTURE), "ldr", false),
        ("dependent", Some("ldr"), crate::FRAME_TARGET_GRAPH_OUTPUT, true),
    ] {
        pipeline.add_feature(Box::new(CaptureFeature {
            id,
            input,
            output,
            in_capture,
        }));
    }
    world.insert_resource(pipeline);
    world.insert_resource(Built::default());
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings {
        render_scale: 0.5,
        sample_count: 4,
        ..Default::default()
    };
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    frame.render_output(&mut world, RenderOutputDescriptor::default());
    assert_eq!(
        *world.resource::<Built>().0.lock().unwrap(),
        [
            ("scene", (32, 32), false),
            ("post", (32, 32), false),
            ("dependent", (32, 32), false),
        ]
    );
    world.resource::<Built>().0.lock().unwrap().clear();
    frame.render_output(
        &mut world,
        RenderOutputDescriptor {
            capture: true,
            ..Default::default()
        },
    );
    assert_eq!(
        *world.resource::<Built>().0.lock().unwrap(),
        [("scene", (64, 64), true)],
        "capture builds the scene at native size and skips unavailable post inputs"
    );
    let compiled = frame.graph.compile().unwrap();
    assert_eq!(
        compiled.pass_order.len(),
        1,
        "retained capture scene survives dead-pass removal"
    );
    assert_eq!(frame.graph.sample_count(), 4);
}

#[test]
fn a_capture_does_not_take_the_normal_outputs_once_per_frame_features() {
    let mut world = once_per_frame_world();
    let normal = camera_output(1, CameraSourceKind::Camera3D, CameraViewport::FULL);
    let capture = RenderOutputDescriptor {
        capture: true,
        ..camera_output(2, CameraSourceKind::Camera3D, CameraViewport::FULL)
    };
    assert_eq!(draws_once(&mut world, &[normal, capture], true), [true, false]);
}

#[test]
fn partial_capture_keeps_the_authored_scene_clear() {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(CaptureFeature {
        id: "scene",
        input: None,
        output: SCENE_COLOR_GRAPH_TEXTURE,
        in_capture: true,
    }));
    world.insert_resource(pipeline);
    world.insert_resource(Built::default());
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let clear = acacia_rhi::Color {
        r: 2.0,
        g: 1.0,
        b: 0.5,
        a: 1.0,
    };
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    frame.render_output(
        &mut world,
        RenderOutputDescriptor {
            capture: true,
            viewport: CameraViewport {
                x: 0.5,
                width: 0.5,
                ..CameraViewport::FULL
            },
            color_clear: Some(clear),
            ..Default::default()
        },
    );
    assert!(
        world.resource::<CurrentRenderCameraOutput>().clears_color,
        "a partial capture clears its isolated scene texture"
    );
    assert_eq!(frame.graph.color_clear(), Some(clear));
    assert_eq!(frame.graph.native_output_rect(), (32, 0, 32, 64));
}
