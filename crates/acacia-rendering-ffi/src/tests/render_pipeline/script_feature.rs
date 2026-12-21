use acacia_core::Color;
use acacia_ecs::World;
use acacia_render::config::assemble_default_renderers;
use acacia_render::script_feature::{
    AcaciaRenderPasses, AcaciaRenderTarget, ClearTargetPass, PASS_BUFFER_MAGIC, PASS_BUFFER_VERSION, encode_pass_buffer,
};
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, CameraRenderers, RenderPassEvent, engine::RhiRenderGraph};
use acacia_rhi::TextureFormat;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::acacia_render_pipeline_submit_script_feature_passes;

struct StubNativeFeature {
    id: &'static str,
    event: RenderPassEvent,
    order: i32,
    creates_hdr: bool,
}

impl AcaciaRenderFeature for StubNativeFeature {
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
        graph.add_pass(self.id, |b| {
            if creates_hdr {
                b.write_color("hdr", TextureFormat::Rgba16Float);
            } else {
                b.read_scene_color();
                b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
            }
        });
    }
}

fn setup_world() -> World {
    let mut world = World::new();
    let mut renderer = AcaciaRenderer::new();
    renderer.add_feature(Box::new(StubNativeFeature {
        id: "acacia::opaque",
        event: RenderPassEvent::Opaques,
        order: 0,
        creates_hdr: true,
    }));
    renderer.add_feature(Box::new(StubNativeFeature {
        id: "acacia::tonemap",
        event: RenderPassEvent::PostProcessing,
        order: 0,
        creates_hdr: false,
    }));
    world.insert_resource(renderer);
    world.insert_resource(CameraRenderers::default());
    assemble_default_renderers(&mut world).unwrap();
    world
}

#[test]
fn submit_script_feature_passes_places_and_executes_in_order() {
    let mut world = setup_world();
    let mut passes = AcaciaRenderPasses::new();
    passes.clear_target(
        ClearTargetPass::new(AcaciaRenderTarget::CAMERA_COLOR)
            .with_name("ffi_script_clear")
            .with_color(Color::GREEN),
    );
    let payload = encode_pass_buffer(&passes).unwrap();
    let id = b"game::CSharpFeature";
    let event = b"AfterOpaques";

    enter_world(&mut world, |_| {
        // SAFETY: pointers reference valid stack buffers for the call duration.
        let status = unsafe {
            acacia_render_pipeline_submit_script_feature_passes(
                0,
                std::ptr::null(),
                id.as_ptr(),
                id.len() as i32,
                event.as_ptr(),
                event.len() as i32,
                25,
                0,
                payload.as_ptr(),
                payload.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
    });

    let mut graph = RhiRenderGraph::new(64, 64);
    world
        .resource::<AcaciaRenderer>()
        .clone()
        .build_graph(&mut graph, &world);
    let names = acacia_render::debug::pass_names(&graph);
    assert_eq!(names, vec!["acacia::opaque", "ffi_script_clear", "acacia::tonemap"]);

    let info = world.resource::<AcaciaRenderer>().feature_info();
    let script_info = info.iter().find(|entry| entry.id == "game::CSharpFeature").unwrap();
    assert_eq!(script_info.event, Some(RenderPassEvent::AfterOpaques));
    assert_eq!(script_info.order, 25);
}

#[test]
fn submit_script_feature_passes_rejects_bad_version_unknown_command_and_invalid_args() {
    let mut world = setup_world();
    let id = b"game::BadFeature";
    let event = b"AfterOpaques";

    let mut bad_version = Vec::new();
    bad_version.extend_from_slice(&PASS_BUFFER_MAGIC);
    bad_version.extend_from_slice(&(PASS_BUFFER_VERSION + 1).to_le_bytes());
    bad_version.extend_from_slice(&0_u16.to_le_bytes());
    bad_version.extend_from_slice(&0_u32.to_le_bytes());

    let mut bad_command = Vec::new();
    bad_command.extend_from_slice(&PASS_BUFFER_MAGIC);
    bad_command.extend_from_slice(&PASS_BUFFER_VERSION.to_le_bytes());
    bad_command.extend_from_slice(&0_u16.to_le_bytes());
    bad_command.extend_from_slice(&1_u32.to_le_bytes());
    bad_command.extend_from_slice(&999_u16.to_le_bytes());
    bad_command.extend_from_slice(&0_u32.to_le_bytes());

    let valid_payload = encode_pass_buffer(&AcaciaRenderPasses::new()).unwrap();

    enter_world(&mut world, |_| {
        // SAFETY: pointers reference valid stack buffers or empty spans for the call duration.
        unsafe {
            assert_eq!(
                acacia_render_pipeline_submit_script_feature_passes(
                    0,
                    std::ptr::null(),
                    id.as_ptr(),
                    id.len() as i32,
                    event.as_ptr(),
                    event.len() as i32,
                    0,
                    0,
                    bad_version.as_ptr(),
                    bad_version.len() as i32,
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_render_pipeline_submit_script_feature_passes(
                    0,
                    std::ptr::null(),
                    id.as_ptr(),
                    id.len() as i32,
                    event.as_ptr(),
                    event.len() as i32,
                    0,
                    0,
                    bad_command.as_ptr(),
                    bad_command.len() as i32,
                ),
                StatusCode::InvalidArgument
            );
            let bad_event = b"NotAnEvent";
            assert_eq!(
                acacia_render_pipeline_submit_script_feature_passes(
                    0,
                    std::ptr::null(),
                    id.as_ptr(),
                    id.len() as i32,
                    bad_event.as_ptr(),
                    bad_event.len() as i32,
                    0,
                    0,
                    valid_payload.as_ptr(),
                    valid_payload.len() as i32,
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_render_pipeline_submit_script_feature_passes(
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    event.as_ptr(),
                    event.len() as i32,
                    0,
                    0,
                    valid_payload.as_ptr(),
                    valid_payload.len() as i32,
                ),
                StatusCode::InvalidArgument
            );
        }
    });
    assert!(!world.resource::<AcaciaRenderer>().has_feature("game::BadFeature"));
}
