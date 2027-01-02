use acacia_core::engine::EntityBits;
use std::sync::{Arc, Mutex};

use acacia_app::RenderLayerMask;
use acacia_core::{Color, Entity};
use acacia_ecs::World;
use acacia_gpu::TextureFormat as GpuTextureFormat;
use acacia_rhi::TextureFormat;

use crate::camera::{CameraClearMode, CameraViewport, CurrentRenderCamera, CurrentRenderCameraOutput};
use crate::camera_source::CameraSourceKind;
use crate::config::assemble_default_renderers;
use crate::engine::{NativeRenderFeature, RhiRenderGraph, with_rhi_and_world};
use crate::feature::{AcaciaRenderFeature, RenderPassEvent};
use crate::material::MaterialPassTag;
use crate::pipeline::{AcaciaRenderer, CameraRenderers};
use crate::render_graph::{
    BlitDesc, BlurDesc, ClearDesc, GraphTextureDesc, RenderGraph, RenderGraphContext, RendererListDesc,
};
use crate::script_feature::{
    AcaciaRenderCamera, ScriptFeatureCallback, install_script_feature_host, register_host_render_feature,
    register_render_feature,
};

struct NativeStubFeature {
    id: &'static str,
    event: RenderPassEvent,
    order: i32,
    pass_name: &'static str,
    creates_hdr: bool,
}

impl AcaciaRenderFeature for NativeStubFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.event)
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        let _ = with_rhi_and_world(graph, ctx, |rhi, _world| {
            let creates_hdr = self.creates_hdr;
            rhi.add_pass(self.pass_name, |b| {
                if creates_hdr {
                    b.write_color("hdr", TextureFormat::Rgba16Float);
                    b.write_depth("depth", TextureFormat::Depth32Float);
                } else {
                    b.read_scene_color();
                    b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
                }
            });
        });
    }
}

impl NativeRenderFeature for NativeStubFeature {}

struct RecordingRustFeature {
    id: &'static str,
    event: RenderPassEvent,
    order: i32,
    pass_name: String,
    seen_cameras: Arc<Mutex<Vec<AcaciaRenderCamera>>>,
}

impl AcaciaRenderFeature for RecordingRustFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.event)
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        if let Some(camera) = ctx.camera() {
            self.seen_cameras.lock().unwrap().push(camera.clone());
        }
        let Some(color) = graph.camera_color() else {
            return;
        };
        graph
            .add_raster_pass(&self.pass_name, |pass| {
                pass.write_color(color)?;
                pass.clear(ClearDesc::new().with_color(Color::RED.to_linear()))?;
                Ok(())
            })
            .unwrap();
    }
}

#[test]
fn render_pass_event_round_trips_by_name() {
    for event in RenderPassEvent::ALL.iter().copied() {
        let name = event.name();
        assert_eq!(RenderPassEvent::from_name(name), Some(event));
        assert_eq!(event.to_string(), name);

        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, format!("\"{name}\""));
        let decoded: RenderPassEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, event);

        let binary_val = acacia_binary::to_value(event).unwrap();
        assert_eq!(binary_val, acacia_binary::Value::String(name.to_owned()));
        let from_binary: RenderPassEvent = acacia_binary::from_value(binary_val).unwrap();
        assert_eq!(from_binary, event);
    }
    assert_eq!(RenderPassEvent::from_name("UnknownEvent"), None);
}

#[test]
fn material_pass_tag_name_matches_built_ins_and_custom() {
    assert_eq!(MaterialPassTag::OPAQUE.name(), "opaque");
    assert_eq!(MaterialPassTag::TRANSPARENT.name(), "transparent");
    assert_eq!(MaterialPassTag::SHADOW.name(), "shadow");
    assert_eq!(MaterialPassTag::DEPTH_ONLY.name(), "depth_only");
    assert_eq!(MaterialPassTag::UI.name(), "ui");
    assert_eq!(MaterialPassTag::SPRITE.name(), "sprite");
    let outline = MaterialPassTag::new("outline");
    assert_eq!(outline.name(), "outline");
    assert!(!outline.is_built_in());
}

#[test]
fn unified_rust_render_feature_records_passes_in_event_order_id_sequence() {
    let mut world = World::new();
    let mut renderer = AcaciaRenderer::new();
    renderer.add_feature(Box::new(NativeStubFeature {
        id: "acacia::opaque",
        event: RenderPassEvent::Opaques,
        order: 0,
        pass_name: "native_opaque",
        creates_hdr: true,
    }));
    renderer.add_feature(Box::new(NativeStubFeature {
        id: "acacia::tonemap",
        event: RenderPassEvent::PostProcessing,
        order: 0,
        pass_name: "native_tonemap",
        creates_hdr: false,
    }));
    world.insert_resource(renderer);
    world.insert_resource(CameraRenderers::default());
    assemble_default_renderers(&mut world).unwrap();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let feature_b = Arc::new(RecordingRustFeature {
        id: "game::b_after",
        event: RenderPassEvent::AfterOpaques,
        order: 20,
        pass_name: "script_b_pass".to_owned(),
        seen_cameras: seen.clone(),
    });
    let feature_a = Arc::new(RecordingRustFeature {
        id: "game::a_before",
        event: RenderPassEvent::AfterOpaques,
        order: -5,
        pass_name: "script_a_pass".to_owned(),
        seen_cameras: seen.clone(),
    });
    register_render_feature(&mut world, CameraSourceKind::Camera3D, None, feature_b).unwrap();
    register_render_feature(&mut world, CameraSourceKind::Camera3D, None, feature_a).unwrap();

    let cam_entity = Entity::new(42, 1);
    world.insert_resource(CurrentRenderCamera {
        entity: Some(cam_entity),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: 0xFF,
    });
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: crate::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        capture: false,
        motion_vectors: false,
        jitters: false,
    });

    let mut graph = RhiRenderGraph::new(320, 180);
    let live = world.resource::<AcaciaRenderer>().clone();
    live.build_graph(&mut graph, &world);

    let pass_names: Vec<&str> = graph.passes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        pass_names,
        vec!["native_opaque", "script_a_pass", "script_b_pass", "native_tonemap"]
    );
    let recorded_cameras = seen.lock().unwrap();
    assert_eq!(recorded_cameras.len(), 2);
    assert_eq!(recorded_cameras[0].entity(), Some(cam_entity));
    assert_eq!(recorded_cameras[0].pixel_width(), 320);
    assert_eq!(recorded_cameras[0].pixel_height(), 180);
    assert_eq!(recorded_cameras[0].culling_mask(), RenderLayerMask::new(0xFF));
    assert!(recorded_cameras[0].is_main());
    assert_eq!(AcaciaRenderCamera::new(32, 32).viewport(), CameraViewport::FULL);
}

#[test]
fn host_registered_feature_drives_render_graph_per_camera_and_survives_reassembly() {
    let mut world = World::new();
    let mut renderer = AcaciaRenderer::new();
    renderer.add_feature(Box::new(NativeStubFeature {
        id: "acacia::opaque",
        event: RenderPassEvent::Opaques,
        order: 0,
        pass_name: "native_opaque",
        creates_hdr: true,
    }));
    renderer.add_feature(Box::new(NativeStubFeature {
        id: "acacia::tonemap",
        event: RenderPassEvent::PostProcessing,
        order: 0,
        pass_name: "native_tonemap",
        creates_hdr: false,
    }));
    world.insert_resource(renderer);
    world.insert_resource(CameraRenderers::default());
    assemble_default_renderers(&mut world).unwrap();

    let cam_a = Entity::new(10, 1);
    let cam_b = Entity::new(20, 1);

    struct DynamicHost {
        cam_a: Entity,
        cam_b: Entity,
    }
    impl ScriptFeatureCallback for DynamicHost {
        fn add_passes(&self, feature_id: &str, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
            if feature_id != "csharp::MyCustomFeature" {
                return;
            }
            let Some(color) = graph.camera_color() else {
                return;
            };
            if ctx.camera().and_then(AcaciaRenderCamera::entity) == Some(self.cam_a) {
                let dst = graph
                    .create_texture(GraphTextureDesc::new("script_hdr_a", GpuTextureFormat::Rgba16Float))
                    .unwrap();
                graph
                    .add_raster_pass("managed_blit_a", |pass| {
                        pass.blit(BlitDesc::new(color, dst))?;
                        Ok(())
                    })
                    .unwrap();
                graph.publish_scene_color(dst).unwrap();
            } else if ctx.camera().and_then(AcaciaRenderCamera::entity) == Some(self.cam_b) {
                let depth = graph.camera_depth();
                graph
                    .add_raster_pass("managed_outline_b", |pass| {
                        pass.write_color(color)?;
                        if let Some(d) = depth {
                            pass.read_depth(d)?;
                        }
                        pass.draw_renderer_list(RendererListDesc::new(MaterialPassTag::new("outline")))?;
                        Ok(())
                    })
                    .unwrap();
            } else {
                let dst = graph
                    .create_texture(GraphTextureDesc::new("host_blur", GpuTextureFormat::Rgba16Float))
                    .unwrap();
                let pass_name = format!("host_blur_{}", ctx.render_width());
                graph
                    .add_raster_pass(&pass_name, |pass| {
                        pass.blur(BlurDesc::new(color, dst, 2.0))?;
                        Ok(())
                    })
                    .unwrap();
            }
        }
    }

    install_script_feature_host(&mut world, Arc::new(DynamicHost { cam_a, cam_b }));
    register_host_render_feature(
        &mut world,
        CameraSourceKind::Camera3D,
        None,
        "csharp::MyCustomFeature",
        "MyCustomFeature",
        RenderPassEvent::AfterTransparents,
        15,
    )
    .unwrap();

    world.insert_resource(CurrentRenderCamera {
        entity: Some(cam_a),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    let mut graph_a = RhiRenderGraph::new(128, 128);
    world
        .resource::<AcaciaRenderer>()
        .clone()
        .build_graph(&mut graph_a, &world);
    let names_a: Vec<&str> = graph_a.passes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names_a, vec!["native_opaque", "managed_blit_a", "native_tonemap"]);
    assert_eq!(graph_a.scene_color(), "script_hdr_a");

    world.insert_resource(CurrentRenderCamera {
        entity: Some(cam_b),
        is_main: false,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    let mut graph_b = RhiRenderGraph::new(128, 128);
    world
        .resource::<AcaciaRenderer>()
        .clone()
        .build_graph(&mut graph_b, &world);
    let names_b: Vec<&str> = graph_b.passes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names_b, vec!["native_opaque", "managed_outline_b", "native_tonemap"]);

    assemble_default_renderers(&mut world).unwrap();
    assert!(
        world
            .resource::<AcaciaRenderer>()
            .has_feature("csharp::MyCustomFeature")
    );

    world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: false,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    let mut graph_host = RhiRenderGraph::new(256, 256);
    world
        .resource::<AcaciaRenderer>()
        .clone()
        .build_graph(&mut graph_host, &world);
    let names_host: Vec<&str> = graph_host.passes.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names_host,
        vec!["native_opaque", "host_blur_256_h", "host_blur_256_v", "native_tonemap"]
    );
}
