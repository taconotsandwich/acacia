use acacia_core::engine::EntityBits;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::sync::Arc;

use acacia_app::{App, FrameExecution, MinimalPlugins, SortLayer, SortOrder};
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, AssetRef, Vector2, Vector4};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Name, Phase, RenderLayers};
use acacia_gpu::{
    BufferPool, BufferStore, RuntimeRenderTextureRegistry, TextureFormat as GpuTextureFormat, TexturePool, TextureStore,
};
use acacia_loader::AssetServer;
use acacia_node::NodeAsset;
use acacia_particles2d::{CpuParticleSystem2D, ParticlePlugin2D, ParticleRenderPlugin2D};
use acacia_render::{
    AcaciaRenderer, CameraClearMode, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, RenderTargetSettings,
    ScreenSize, engine::RhiRenderGraph,
};
use acacia_render2d::{Camera2D, Camera2DJobsPlugin, PixelsPerUnit, RenderPlugin2D, SpritePlugin};
use acacia_rhi::TextureFormat;
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use acacia_shader_test_support::{SIZE, shader_backend, texture};
use acacia_ui::UIPlugin;
use acacia_ui_compiler::{assemble_authoring_manifest, compile_ui_document};
use acacia_ui_core::UINodeDocument;
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UIDocumentStore, UIElementImages, UIExtensionAttachments,
    UIImage, UIMountedExtensions, UIPackageRefusal, UIPackageRegistry, canvas::UICanvas, ui_extension_system,
};
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceFormat};
use acacia_vfx::engine::ui::{VFX_AUTHORING_OWNER, VFX_RUNTIME_EXTENSION, vfx_authoring_fragment};
use acacia_vfx::{ParticleColor, ParticleEffect, ParticleValue};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

/// The image of the render texture with handle `bits`.
fn render(bits: u64) -> UIImage {
    UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(bits)))
}

fn overlay_canvas(document: acacia_loader::Handle<NodeAsset>) -> UICanvas {
    UICanvas::default()
        .with_document_id_handle(document)
        .with_mode(RenderMode::ScreenSpaceOverlay)
        .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
        .with_target_window(PRIMARY_WINDOW_ID)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0))
        .with_reference_resolution(Vector2::new(SIZE as f32, SIZE as f32))
        .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
        .with_match_width_or_height(0.5)
        .with_pixels_per_unit(1.0)
        .with_world_size(Vector2::new(1.0, 1.0))
        .with_depth_test(false)
        .with_face_camera(false)
}

const VFX_MARKUP: &str = r#"<!doctype html>
<html>
  <head>
    <style>
      html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
      #fx { position: absolute; left: 16px; top: 16px; width: 32px; height: 32px; }
    </style>
  </head>
  <body>
    <acacia-vfx id="fx" camera="particles_cam"></acacia-vfx>
  </body>
</html>"#;

fn compiled_vfx_doc(markup: &str) -> Arc<NodeAsset> {
    let manifest = assemble_authoring_manifest(&[vfx_authoring_fragment()]).expect("vfx UI fragment merges");
    Arc::new(compile_ui_document("assets/ui/vfx.html", markup, &manifest).expect("vfx UI markup compiles"))
}

#[test]
fn ui_particles_authoring_requires_vfx_fragment_and_records_package() {
    let core_manifest = assemble_authoring_manifest(&[]).expect("core UI authoring merges");
    assert!(
        compile_ui_document("assets/ui/vfx.html", VFX_MARKUP, &core_manifest).is_err(),
        "<acacia-vfx> must not compile without the VFX authoring fragment"
    );

    let vfx_manifest = assemble_authoring_manifest(&[vfx_authoring_fragment()]).expect("VFX UI manifest merges");
    // legacy-rejected-in-test
    assert!(
        compile_ui_document(
            "assets/ui/vfx.html",
            "<!DOCTYPE html><html><body><vfx-view></vfx-view></body></html>", // legacy-rejected-in-test
            &vfx_manifest
        )
        .is_err(),
        "<vfx-view> must be rejected after rename to <acacia-vfx>" // legacy-rejected-in-test
    );
    let compiled = compile_ui_document("assets/ui/vfx.html", VFX_MARKUP, &vfx_manifest)
        .expect("<acacia-vfx> compiles with VFX fragment");
    let decoded = UINodeDocument::from_node_asset(&compiled).expect("valid UI node document");
    assert!(decoded.packages.iter().any(|pkg| {
        pkg.owner == VFX_AUTHORING_OWNER && pkg.runtime_extension.as_deref() == Some(VFX_RUNTIME_EXTENSION)
    }));
}

#[test]
fn ui_particles_runtime_refuses_without_vfx_plugin_and_tracks_camera_targets() {
    let doc = compiled_vfx_doc(VFX_MARKUP);
    let ui_doc = UINodeDocument::from_node_asset(&doc).expect("valid UI node document");
    let empty_registry = UIPackageRegistry::new();
    assert_eq!(
        empty_registry.refusal(&ui_doc),
        Some(UIPackageRefusal::MissingPackage {
            owner: VFX_AUTHORING_OWNER.to_string(),
        })
    );

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    Name::register(&mut app.world);
    app.add_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        ..Default::default()
    });
    app.add_resource(RuntimeRenderTextureRegistry::new());
    app.add_plugin(SpritePlugin);
    app.add_plugin(UIPlugin);
    app.add_plugin(ParticlePlugin2D);

    assert!(
        app.world.resource::<UIPackageRegistry>().refusal(&ui_doc).is_none(),
        "VfxPlugin must register the VFX authoring descriptor"
    );
    assert!(
        app.world
            .resource::<UIMountedExtensions>()
            .contains(VFX_RUNTIME_EXTENSION)
    );

    let rt_a = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(32, 32, GpuTextureFormat::Rgba8UnormSrgb)
        .unwrap()
        .value();
    let rt_b = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(32, 32, GpuTextureFormat::Rgba8UnormSrgb)
        .unwrap()
        .value();
    let rt_hdr = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(32, 32, GpuTextureFormat::Rgba16Float)
        .unwrap()
        .value();

    let cam_a = app.world.spawn();
    app.world.add_component(cam_a, Name::new("particles_cam"));
    app.world.add_component(
        cam_a,
        Camera2D::default()
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(rt_a),
            ))
            .unwrap(),
    );

    let cam_b = app.world.spawn();
    app.world.add_component(cam_b, Name::new("secondary_cam"));
    app.world.add_component(
        cam_b,
        Camera2D::default()
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(rt_b),
            ))
            .unwrap(),
    );

    let cam_hdr = app.world.spawn();
    app.world.add_component(cam_hdr, Name::new("hdr_cam"));
    app.world.add_component(
        cam_hdr,
        Camera2D::default()
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(rt_hdr),
            ))
            .unwrap(),
    );

    let doc_bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&doc))
        .expect("encode UI node document");
    let handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<NodeAsset>(AssetId::new(), &doc_bytes);
    let canvas = app.world.spawn();
    app.world.add_component(canvas, overlay_canvas(handle));

    app.run_frame(FrameExecution::UpdateOnly);
    assert_eq!(app.world.resource::<UIExtensionAttachments>().len(), 1);
    assert_eq!(app.world.resource::<UIDynamicImageSources>().len(), 1);
    let fx_handle = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(&app.world, "fx")
        .unwrap();
    let fx_node = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .resolve(&app.world, fx_handle)
        .unwrap();
    let source_id = app
        .world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .dynamic_image_at(&app.world, fx_node)
        .expect("<acacia-vfx> must attach a dynamic image source");
    assert_eq!(
        app.world.resource::<UIDynamicImageSources>().format(source_id),
        Some(UIDynamicSourceFormat::Texture)
    );
    assert_eq!(
        app.world.resource::<UIElementImages>().image(canvas, fx_handle),
        Some(render(rt_a))
    );

    // Switch attribute to secondary camera, then unsupported HDR camera, then empty.
    UIDocumentStore::with_instance_mut(&mut app.world, canvas, |world, state| {
        state.set_value(world, fx_handle, "camera", "secondary_cam").unwrap();
    })
    .unwrap();
    ui_extension_system(&mut app.world);
    assert_eq!(
        app.world.resource::<UIElementImages>().image(canvas, fx_handle),
        Some(render(rt_b))
    );

    // An HDR render texture is handed over through the same source; paint
    // cannot show it, so the element draws nothing for it.
    UIDocumentStore::with_instance_mut(&mut app.world, canvas, |world, state| {
        state.set_value(world, fx_handle, "camera", "hdr_cam").unwrap();
    })
    .unwrap();
    ui_extension_system(&mut app.world);
    assert_eq!(
        app.world.resource::<UIElementImages>().image(canvas, fx_handle),
        Some(render(rt_hdr))
    );
    assert_eq!(app.world.resource::<UIDynamicImageSources>().len(), 1);

    // Entity bits fallback also resolves, and unmounting cleans up.
    let cam_a_bits = ((cam_a.generation() as u64) << 32) | cam_a.index() as u64;
    UIDocumentStore::with_instance_mut(&mut app.world, canvas, |world, state| {
        state
            .set_value(world, fx_handle, "camera", &cam_a_bits.to_string())
            .unwrap();
    })
    .unwrap();
    ui_extension_system(&mut app.world);
    assert_eq!(
        app.world.resource::<UIElementImages>().image(canvas, fx_handle),
        Some(render(rt_a))
    );

    app.world.despawn(canvas);
    app.run_frame(FrameExecution::UpdateOnly);
    assert!(app.world.resource::<UIExtensionAttachments>().is_empty());
    assert!(app.world.resource::<UIDynamicImageSources>().is_empty());
    assert!(app.world.resource::<UIElementImages>().is_empty());
}

#[test]
fn vfx_view_presents_rendered_2d_particles_from_camera_render_texture() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let format = TextureFormat::Rgba8UnormSrgb;
    let registries = [
        (
            "acacia-render2d",
            acacia_render2d::pipeline::shader_variants::RENDER2D_SHADER_VARIANTS,
        ),
        ("acacia-vfx", acacia_vfx::engine::SHADER_VARIANT_SETS),
        (
            "acacia-render",
            &[acacia_render::shader_registry::KEYED_SORT_VARIANTS][..],
        ),
        ("acacia-ui-paint", acacia_ui_paint::shader_registry::VARIANT_SETS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    Name::register(&mut app.world);
    app.world.register_component::<RenderLayers>("RenderLayers");
    app.add_resource(gpu.clone());
    let mut textures = TextureStore::new();
    let output = texture(&gpu, &mut textures, format);
    app.add_resource(textures);
    app.add_resource(BufferStore::new());
    app.add_resource(BufferPool::new());
    app.add_resource(TexturePool::new());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_resource(RenderTargetSettings::default());
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(RhiRenderGraph::new(SIZE, SIZE));
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.add_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        ..Default::default()
    });
    app.add_resource(PixelsPerUnit::new(1.0));
    app.add_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        format,
    ));

    let mut targets = RuntimeRenderTextureRegistry::new();
    let particle_target = targets
        .create_with_gpu(
            32,
            32,
            GpuTextureFormat::Rgba8UnormSrgb,
            &gpu,
            &mut app.world.resource_mut::<TextureStore>(),
        )
        .unwrap();
    app.add_resource(targets);

    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(ParticlePlugin2D);
    app.add_plugin(ParticleRenderPlugin2D);
    app.add_plugin(UIPlugin::with_overlay_target(FRAME_TARGET_GRAPH_OUTPUT));
    app.add_plugin(Camera2DJobsPlugin);
    app.add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();

    // Main camera sees only layer 0 and clears to opaque dark blue.
    let main_cam = app.world.spawn();
    app.world.add_component(
        main_cam,
        Camera2D::default()
            .with_priority(0)
            .with_culling_mask(acacia_app::RenderLayerMask::new(1 << 0))
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(0.0, 0.0, 0.6, 1.0)),
    );
    app.world.add_component(main_cam, WorldTransform2D::default());

    // VFX camera sees only layer 1 and draws transparent background + particle to a render texture.
    let vfx_cam = app.world.spawn();
    app.world.add_component(vfx_cam, Name::new("particles_cam"));
    app.world.add_component(
        vfx_cam,
        Camera2D::default()
            .with_priority(-1)
            .with_culling_mask(acacia_app::RenderLayerMask::new(1 << 1))
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(0.0, 0.0, 0.0, 0.0))
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(particle_target.value()),
            ))
            .unwrap(),
    );
    app.world.add_component(vfx_cam, WorldTransform2D::default());

    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 4;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(16.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).color =
        ParticleColor::constant(Vector4::new(1.0, 0.0, 0.0, 1.0));
    acacia_vfx::engine::effect::culling_mut(&mut effect).simulate_off_screen = true;
    let effect_id = AssetId::new();
    let effect_bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).unwrap()).unwrap();
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(effect_id, &effect_bytes);

    let emitter = app.world.spawn();
    let mut system = CpuParticleSystem2D::from_ref(AssetRef::new(effect_id));
    system.emit(1);
    app.world.add_component(emitter, system);
    app.world.add_component(emitter, WorldTransform2D::default());
    app.world.add_component(emitter, RenderLayers(1 << 1));

    let doc = compiled_vfx_doc(VFX_MARKUP);
    let doc_bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&doc))
        .expect("encode UI node document");
    let ui_handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<NodeAsset>(AssetId::new(), &doc_bytes);
    let canvas = app.world.spawn();
    app.world.add_component(canvas, overlay_canvas(ui_handle));

    // Frame 1 renders the 2D particle into particle_target; Frame 2 copies
    // particle_target in ui_element_image_system and composites `<acacia-vfx>`.
    for _ in 0..2 {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
            .advance_seconds_before_schedule(1.0 / 60.0);
        app.run_frame(FrameExecution::UpdateAndRender);
    }

    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        app.world.resource::<TextureStore>().texture(output).unwrap(),
        SIZE,
        SIZE,
    ));
    let at = |x: u32, y: u32| -> [u8; 4] {
        let offset = ((y * SIZE + x) * 4) as usize;
        pixels[offset..offset + 4].try_into().unwrap()
    };

    let center = at(32, 32);
    assert!(
        center[0] > 200 && center[1] < 20 && center[2] < 20,
        "center of <acacia-vfx> must display the red VFX particle from particles_cam: {center:?}"
    );
    let corner_in_vfx = at(17, 17);
    assert!(
        corner_in_vfx[0] < 10 && corner_in_vfx[2] > 100,
        "transparent regions inside <acacia-vfx> composite cleanly over main camera background: {corner_in_vfx:?}"
    );
    let outside_vfx = at(4, 4);
    assert!(
        outside_vfx[0] < 10 && outside_vfx[2] > 100,
        "main camera must cull layer 1 particles outside <acacia-vfx>: {outside_vfx:?}"
    );
}
