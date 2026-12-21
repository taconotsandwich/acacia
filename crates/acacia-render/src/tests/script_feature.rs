use std::sync::{Arc, Mutex};

use acacia_core::{Color, Entity};
use acacia_ecs::World;
use acacia_rhi::TextureFormat;

use crate::camera::{CameraClearMode, CameraViewport, CurrentRenderCamera, CurrentRenderCameraOutput};
use crate::camera_source::CameraSourceKind;
use crate::config::assemble_default_renderers;
use crate::feature::{AcaciaRenderFeature, RenderPassEvent};
use crate::graph::RhiRenderGraph;
use crate::material::MaterialPassTag;
use crate::pipeline::{AcaciaRenderer, CameraRenderers};
use crate::script_feature::{
    AcaciaRenderCamera, AcaciaRenderFeatureScript, AcaciaRenderPasses, AcaciaRenderTarget, BlitPass, BlurPass,
    ClearTargetPass, DrawMaterialPass, PASS_BUFFER_MAGIC, PASS_BUFFER_VERSION, ScriptFeatureCallback,
    ScriptFeaturePassBuffers, ScriptMaterialPassDrawer, ScriptPassError, decode_pass_buffer, encode_pass_buffer,
    install_script_feature_host, record_script_passes, register_script_feature, submit_script_feature_passes,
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

    fn build(&self, graph: &mut RhiRenderGraph, _world: &World) {
        let creates_hdr = self.creates_hdr;
        graph.add_pass(self.pass_name, |b| {
            if creates_hdr {
                b.write_color("hdr", TextureFormat::Rgba16Float);
                b.write_depth("depth", TextureFormat::Depth32Float);
            } else {
                b.read_scene_color();
                b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
            }
        });
    }
}

struct RecordingRustScript {
    id: String,
    event: RenderPassEvent,
    order: i32,
    pass_name: String,
    seen_cameras: Arc<Mutex<Vec<AcaciaRenderCamera>>>,
}

impl AcaciaRenderFeatureScript for RecordingRustScript {
    fn id(&self) -> &str {
        &self.id
    }

    fn event(&self) -> RenderPassEvent {
        self.event
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn add_passes(&self, passes: &mut AcaciaRenderPasses, camera: &AcaciaRenderCamera) {
        self.seen_cameras.lock().unwrap().push(camera.clone());
        passes.clear_target(
            ClearTargetPass::new(AcaciaRenderTarget::CAMERA_COLOR)
                .with_name(self.pass_name.clone())
                .with_color(Color::RED),
        );
    }
}

#[test]
fn render_pass_event_round_trips_by_name() {
    for event in RenderPassEvent::ALL {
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
    let outline = MaterialPassTag::new("outline");
    assert_eq!(outline.name(), "outline");
    assert!(!outline.is_built_in());
}

#[test]
fn versioned_pass_buffer_round_trips_all_commands() {
    let mut passes = AcaciaRenderPasses::new();
    assert!(passes.is_empty());
    passes
        .clear_target(
            ClearTargetPass::new(AcaciaRenderTarget::CAMERA_COLOR)
                .with_name("clear_scene")
                .with_color(Color::new(0.1, 0.2, 0.3, 1.0))
                .with_clear_depth(false),
        )
        .blit(
            BlitPass::new(AcaciaRenderTarget::CAMERA_COLOR, AcaciaRenderTarget::named("tinted"))
                .with_name("tint_blit")
                .with_tint(Color::new(1.0, 0.8, 0.6, 1.0))
                .with_publish_scene_color(true),
        )
        .blur(
            BlurPass::new(
                AcaciaRenderTarget::named("tinted"),
                AcaciaRenderTarget::named("blurred"),
            )
            .with_name("soft_blur")
            .with_sigma(3.5)
            .with_publish_scene_color(true),
        )
        .draw_material_pass(
            DrawMaterialPass::new(MaterialPassTag::new("outline"), AcaciaRenderTarget::CAMERA_COLOR)
                .with_name("draw_outlines")
                .with_depth(Some(AcaciaRenderTarget::CAMERA_DEPTH))
                .with_culling_mask(Some(0b1010)),
        );
    assert_eq!(passes.len(), 4);

    let encoded = encode_pass_buffer(&passes).unwrap();
    let decoded = decode_pass_buffer(&encoded).unwrap();
    assert_eq!(decoded.version(), PASS_BUFFER_VERSION);
    assert_eq!(decoded.command_count(), 4);

    let mut reencoded = AcaciaRenderPasses::new();
    reencoded.commands = decoded.commands.clone();
    assert_eq!(encode_pass_buffer(&reencoded).unwrap(), encoded);
}

#[test]
fn versioned_pass_buffer_rejects_unknown_version_and_unknown_command() {
    let unsupported_version = PASS_BUFFER_VERSION + 1;
    let mut bad_version = Vec::new();
    bad_version.extend_from_slice(&PASS_BUFFER_MAGIC);
    bad_version.extend_from_slice(&unsupported_version.to_le_bytes());
    bad_version.extend_from_slice(&0_u16.to_le_bytes());
    bad_version.extend_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        decode_pass_buffer(&bad_version),
        Err(ScriptPassError::UnsupportedVersion {
            version: unsupported_version
        })
    );

    let mut bad_command = Vec::new();
    bad_command.extend_from_slice(&PASS_BUFFER_MAGIC);
    bad_command.extend_from_slice(&PASS_BUFFER_VERSION.to_le_bytes());
    bad_command.extend_from_slice(&0_u16.to_le_bytes());
    bad_command.extend_from_slice(&1_u32.to_le_bytes());
    bad_command.extend_from_slice(&777_u16.to_le_bytes());
    bad_command.extend_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        decode_pass_buffer(&bad_command),
        Err(ScriptPassError::UnknownCommand { tag: 777 })
    );

    let mut bad_magic = bad_version.clone();
    bad_magic[0] = b'X';
    assert_eq!(decode_pass_buffer(&bad_magic), Err(ScriptPassError::InvalidMagic));

    let mut bad_flags = Vec::new();
    bad_flags.extend_from_slice(&PASS_BUFFER_MAGIC);
    bad_flags.extend_from_slice(&PASS_BUFFER_VERSION.to_le_bytes());
    bad_flags.extend_from_slice(&1_u16.to_le_bytes());
    bad_flags.extend_from_slice(&0_u32.to_le_bytes());
    assert_eq!(
        decode_pass_buffer(&bad_flags),
        Err(ScriptPassError::UnsupportedFlags { flags: 1 })
    );

    let mut trailing = encode_pass_buffer(&AcaciaRenderPasses::new()).unwrap();
    trailing.push(0xAA);
    assert_eq!(
        decode_pass_buffer(&trailing),
        Err(ScriptPassError::TrailingBytes { remaining: 1 })
    );
}

#[test]
fn invalid_descriptors_fail_cleanly_without_panicking() {
    let mut bad_target = AcaciaRenderPasses::new();
    bad_target.clear_target(ClearTargetPass::new(AcaciaRenderTarget::named("   ")));
    assert!(matches!(
        encode_pass_buffer(&bad_target),
        Err(ScriptPassError::InvalidTargetName { .. })
    ));

    let mut same_blit = AcaciaRenderPasses::new();
    same_blit.blit(BlitPass::new(
        AcaciaRenderTarget::CAMERA_COLOR,
        AcaciaRenderTarget::CAMERA_COLOR,
    ));
    assert!(matches!(
        encode_pass_buffer(&same_blit),
        Err(ScriptPassError::SameSourceAndDestination { .. })
    ));

    let mut nan_color = AcaciaRenderPasses::new();
    nan_color.clear_target(
        ClearTargetPass::new(AcaciaRenderTarget::CAMERA_COLOR).with_color(Color::new(f32::NAN, 0.0, 0.0, 1.0)),
    );
    assert_eq!(encode_pass_buffer(&nan_color), Err(ScriptPassError::InvalidColor));

    let mut neg_sigma = AcaciaRenderPasses::new();
    neg_sigma.blur(BlurPass::new(AcaciaRenderTarget::CAMERA_COLOR, AcaciaRenderTarget::named("out")).with_sigma(-1.0));
    assert!(matches!(
        encode_pass_buffer(&neg_sigma),
        Err(ScriptPassError::InvalidSigma { .. })
    ));

    // Recording against a graph missing the target fails with a typed error.
    let mut passes = AcaciaRenderPasses::new();
    passes.clear_target(ClearTargetPass::new(AcaciaRenderTarget::named("nonexistent")));
    let decoded = decode_pass_buffer(&encode_pass_buffer(&passes).unwrap()).unwrap();
    let mut graph = RhiRenderGraph::new(64, 64);
    let world = World::new();
    assert_eq!(
        record_script_passes(&mut graph, &world, &decoded),
        Err(ScriptPassError::UnknownTarget {
            target: "nonexistent".to_owned()
        })
    );
}

#[test]
fn rust_script_feature_records_passes_in_event_order_id_sequence() {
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
    let script_b = Arc::new(RecordingRustScript {
        id: "game::b_after".to_owned(),
        event: RenderPassEvent::AfterOpaques,
        order: 20,
        pass_name: "script_b_pass".to_owned(),
        seen_cameras: seen.clone(),
    });
    let script_a = Arc::new(RecordingRustScript {
        id: "game::a_before".to_owned(),
        event: RenderPassEvent::AfterOpaques,
        order: -5,
        pass_name: "script_a_pass".to_owned(),
        seen_cameras: seen.clone(),
    });
    register_script_feature(&mut world, CameraSourceKind::Camera3D, None, script_b).unwrap();
    register_script_feature(&mut world, CameraSourceKind::Camera3D, None, script_a).unwrap();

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
    assert_eq!(recorded_cameras[0].culling_mask(), 0xFF);
    assert!(recorded_cameras[0].is_main());
}

#[test]
fn submitted_per_camera_pass_buffer_and_host_callback_execute_in_order() {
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

    let mut passes_a = AcaciaRenderPasses::new();
    passes_a.blit(
        BlitPass::new(
            AcaciaRenderTarget::CAMERA_COLOR,
            AcaciaRenderTarget::named("script_hdr_a"),
        )
        .with_name("managed_blit_a")
        .with_publish_scene_color(true),
    );
    let mut passes_b = AcaciaRenderPasses::new();
    passes_b.draw_material_pass(
        DrawMaterialPass::new(MaterialPassTag::new("outline"), AcaciaRenderTarget::CAMERA_COLOR)
            .with_name("managed_outline_b")
            .with_depth(Some(AcaciaRenderTarget::CAMERA_DEPTH)),
    );

    submit_script_feature_passes(
        &mut world,
        CameraSourceKind::Camera3D,
        None,
        "csharp::MyCustomFeature",
        RenderPassEvent::AfterTransparents,
        15,
        Some(cam_a),
        &encode_pass_buffer(&passes_a).unwrap(),
    )
    .unwrap();
    submit_script_feature_passes(
        &mut world,
        CameraSourceKind::Camera3D,
        None,
        "csharp::MyCustomFeature",
        RenderPassEvent::AfterTransparents,
        15,
        Some(cam_b),
        &encode_pass_buffer(&passes_b).unwrap(),
    )
    .unwrap();

    // Camera A gets its own blit pass and publishes scene color for tonemap.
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

    // Camera B gets its own outline draw pass.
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

    // Re-assembling renderers preserves registered script features.
    assemble_default_renderers(&mut world).unwrap();
    assert!(
        world
            .resource::<AcaciaRenderer>()
            .has_feature("csharp::MyCustomFeature")
    );

    // Installing a host callback overrides per-camera pass collection dynamically.
    struct DynamicHost;
    impl ScriptFeatureCallback for DynamicHost {
        fn collect_passes(&self, feature_id: &str, camera: &AcaciaRenderCamera) -> Option<Vec<u8>> {
            if feature_id != "csharp::MyCustomFeature" {
                return None;
            }
            let mut passes = AcaciaRenderPasses::new();
            passes.blur(
                BlurPass::new(AcaciaRenderTarget::CAMERA_COLOR, AcaciaRenderTarget::named("host_blur"))
                    .with_name(format!("host_blur_{}", camera.pixel_width()))
                    .with_sigma(2.0),
            );
            Some(encode_pass_buffer(&passes).unwrap())
        }
    }
    install_script_feature_host(&mut world, Arc::new(DynamicHost));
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
    assert!(world.resource::<ScriptFeaturePassBuffers>().take_errors().is_empty());
}

#[test]
fn script_feature_missing_target_records_typed_error_without_panicking() {
    let mut world = World::new();
    let mut renderer = AcaciaRenderer::new();
    renderer.add_feature(Box::new(NativeStubFeature {
        id: "acacia::opaque",
        event: RenderPassEvent::Opaques,
        order: 0,
        pass_name: "native_opaque",
        creates_hdr: true,
    }));
    world.insert_resource(renderer);
    world.insert_resource(CameraRenderers::default());
    assemble_default_renderers(&mut world).unwrap();

    let mut passes = AcaciaRenderPasses::new();
    passes.clear_target(ClearTargetPass::new(AcaciaRenderTarget::named("does_not_exist")));
    submit_script_feature_passes(
        &mut world,
        CameraSourceKind::Camera3D,
        None,
        "csharp::BadTargetFeature",
        RenderPassEvent::AfterOpaques,
        0,
        None,
        &encode_pass_buffer(&passes).unwrap(),
    )
    .unwrap();

    let mut graph = RhiRenderGraph::new(64, 64);
    world
        .resource::<AcaciaRenderer>()
        .clone()
        .build_graph(&mut graph, &world);
    let errors = world.resource::<ScriptFeaturePassBuffers>().take_errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, "csharp::BadTargetFeature");
    assert_eq!(
        errors[0].1,
        ScriptPassError::UnknownTarget {
            target: "does_not_exist".to_owned()
        }
    );
}

#[test]
fn script_material_pass_drawer_receives_tag_and_culling_mask() {
    let mut world = World::new();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let observed_clone = observed.clone();
    let mut drawer = ScriptMaterialPassDrawer::default();
    drawer.register(move |_ctx, _world, _res, tag, mask| {
        observed_clone.lock().unwrap().push((tag.clone(), mask));
    });
    world.insert_resource(drawer);

    let mut passes = AcaciaRenderPasses::new();
    passes.draw_material_pass(
        DrawMaterialPass::new(MaterialPassTag::new("outline"), AcaciaRenderTarget::CAMERA_COLOR)
            .with_name("outline_pass")
            .with_culling_mask(Some(0x0F)),
    );
    let decoded = decode_pass_buffer(&encode_pass_buffer(&passes).unwrap()).unwrap();
    let mut graph = RhiRenderGraph::new(32, 32);
    graph.add_pass("seed", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
    });
    record_script_passes(&mut graph, &world, &decoded).unwrap();
    assert_eq!(graph.passes.len(), 2);
    assert_eq!(graph.passes[1].name, "outline_pass");
    assert!(graph.render_world_callbacks.contains_key(&crate::PassId(1)));
    assert_eq!(AcaciaRenderCamera::new(32, 32).viewport(), CameraViewport::FULL);
}
