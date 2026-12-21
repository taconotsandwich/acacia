use std::collections::HashMap;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_ecs::world::World;
use acacia_gpu::{GpuError, GpuTextureId};
use acacia_render::engine::NativeRenderFeature;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::target_settings::RenderTargetSettings;
use acacia_shader::ShaderError;
use glam::Vec3;

use crate::effect::{BlendMode, ParticleEffect, RenderConfig, RenderMode};
use crate::emitter::ParticleBackend;
use crate::events::ParticleDimension;
use crate::render_gpu::compute::GpuEmitterId;
use crate::render_gpu::state::{GpuDrawList, GpuDrawShape};

use super::draw_order::DrawRank;
use super::feature::{AcaciaVfxBillboardFeature, register_vfx_render_systems};
use super::gpu_draw::{GpuStageView, GpuStaged, PipelineBatch, is_pipeline_not_ready, stage_gpu_draws};
use super::output_depth::VFX_OUTPUT_DEPTH_TARGET;
use super::prepare::{
    prepare_vfx_instances_system, prepare_vfx_render_resources_system, prepare_vfx_view_uniform_system,
};
use super::resources::{EmitterKey, VfxRenderResources, select_texture_bind_group};
use super::scratch::VfxInstancePrepScratch;
use super::targets::{
    VFX_COLOR_TARGET, VFX_DEPTH_TARGET, VFX_HDR_COLOR_TARGET, VfxBillboardTarget, VfxDrawUniform, VfxViewUniform,
    billboard_color_format,
};
use super::textures::{
    VfxParticleTextures, collect_authored_texture_ids, prepare_vfx_particle_textures_system, unreferenced_textures,
};
use super::view::{VfxViewBuffer, effect_texture, resolve_effect_texture, target_formats};
mod registry;
use crate::test_support::components::TestCpuSystem;

#[test]
fn view_uniform_layout_matches_shader() {
    // 4x4 mat (64) + right (16) + up (16) + params (16).
    assert_eq!(std::mem::size_of::<VfxViewUniform>(), 112);
    assert_eq!(std::mem::align_of::<VfxViewUniform>() % 4, 0);
}

#[test]
fn lazy_init_no_op_without_gpu() {
    let mut world = World::new();
    prepare_vfx_render_resources_system(&mut world);
    assert!(world.get_resource::<VfxRenderResources>().is_none());
}

#[test]
fn view_uniform_no_op_without_gpu_or_resources() {
    let mut world = World::new();
    prepare_vfx_view_uniform_system(&mut world);
    assert!(world.get_resource::<VfxViewBuffer>().is_none());
}

#[test]
fn instances_system_no_op_without_resources() {
    let mut world = World::new();
    // No VfxRenderResources, no GpuDevice: must not panic.
    prepare_vfx_instances_system(&mut world);
}

#[test]
fn emitter_cache_key_separates_2d_3d_and_backends_on_same_entity() {
    let entity = Entity::new(4, 0);
    let key_3d = EmitterKey::new(entity, ParticleDimension::D3);
    let key_2d = EmitterKey::new(entity, ParticleDimension::D2);
    let key_3d_gpu = key_3d.on_gpu();
    let key_2d_gpu = key_2d.on_gpu();
    assert_ne!(key_3d, key_2d);
    assert_ne!(key_3d, key_3d_gpu);
    assert_ne!(key_2d, key_2d_gpu);
}

#[test]
fn instance_prep_scratch_reuses_gpu_staged_capacity() {
    let key = EmitterKey::new(Entity::new(5, 0), ParticleDimension::D3);
    let mut scratch = VfxInstancePrepScratch::default();

    scratch.begin_frame();
    scratch.gpu.reserve(16);
    scratch.gpu.push(GpuStaged {
        id: GpuEmitterId {
            entity: Entity::new(5, 0),
            dimension: ParticleDimension::D3,
            instance: Default::default(),
            backend: ParticleBackend::Cpu,
        },
        key,
        shape: GpuDrawShape::Billboard,
        blend: BlendMode::Alpha,
        texture: None,
        uniform: VfxDrawUniform::default(),
        rank: DrawRank {
            sorting_order: 0,
            depth: None,
        },
    });
    let capacity = scratch.gpu.capacity();

    scratch.begin_frame();
    assert!(scratch.gpu.is_empty());
    assert_eq!(scratch.gpu.capacity(), capacity);
}

fn compiled(effect: &ParticleEffect) -> Arc<crate::compiled::CompiledEffect> {
    Arc::new(crate::compiled::CompiledEffect::compile(effect))
}

#[test]
fn staging_filters_gpu_draw_list_by_dimension_and_camera_layers() {
    let mut world = World::new();
    world.register_component::<acacia_ecs::RenderLayers>("RenderLayers");
    let visible = world.spawn();
    let hidden = world.spawn();
    world.add_component(hidden, acacia_ecs::RenderLayers(1 << 2));
    let other_dim = world.spawn();

    world.insert_resource(GpuDrawList {
        items: vec![
            crate::render_gpu::state::GpuDrawItem {
                id: GpuEmitterId {
                    entity: visible,
                    dimension: ParticleDimension::D3,
                    instance: Default::default(),
                    backend: ParticleBackend::Cpu,
                },
                sub: None,
                effect: compiled(&ParticleEffect::default()),
                shape: GpuDrawShape::Billboard,
                position: Vec3::ZERO,
                sorting_order: 0,
            },
            crate::render_gpu::state::GpuDrawItem {
                id: GpuEmitterId {
                    entity: hidden,
                    dimension: ParticleDimension::D3,
                    instance: Default::default(),
                    backend: ParticleBackend::Cpu,
                },
                sub: None,
                effect: compiled(&ParticleEffect::default()),
                shape: GpuDrawShape::Billboard,
                position: Vec3::ZERO,
                sorting_order: 0,
            },
            crate::render_gpu::state::GpuDrawItem {
                id: GpuEmitterId {
                    entity: other_dim,
                    dimension: ParticleDimension::D2,
                    instance: Default::default(),
                    backend: ParticleBackend::Cpu,
                },
                sub: None,
                effect: compiled(&ParticleEffect::default()),
                shape: GpuDrawShape::Billboard,
                position: Vec3::ZERO,
                sorting_order: 0,
            },
        ],
    });
    let mut scratch = VfxInstancePrepScratch::default();
    scratch.begin_frame();
    stage_gpu_draws(
        &world,
        &mut scratch,
        &GpuStageView {
            dimension: ParticleDimension::D3,
            camera: Vec3::ZERO,
            mask: 1,
        },
    );
    let keys: Vec<EmitterKey> = scratch.draw_order().into_iter().map(|(key, _)| key).collect();
    assert_eq!(keys, vec![EmitterKey::new(visible, ParticleDimension::D3)]);
}

#[test]
fn register_vfx_render_systems_installs_instance_prep_scratch() {
    let mut app = App::new();
    register_vfx_render_systems(&mut app);
    assert!(app.world.get_resource::<VfxInstancePrepScratch>().is_some());
    assert!(app.world.get_resource::<VfxParticleTextures>().is_some());
}

#[test]
fn effect_texture_reads_the_authored_asset_id() {
    // The miss this fixes: the loader parses `ParticleEffect::texture` and
    // registers it as an asset dependency, but nothing under `render/` ever
    // read the field back, so no particle texture was ever uploaded or
    // bound and every emitter drew the default 1x1 white. The renderer must
    // now read the id an effect authored — the same shape `sheet_grid`
    // reads the texture-sheet grid the instance builder needs.
    let texture_id = AssetId::new();
    let mut effect = ParticleEffect::default();
    effect.render.texture = AssetRef::new(texture_id);
    assert_eq!(
        effect_texture(&effect),
        Some(texture_id),
        "an authored particle texture must reach the renderer"
    );
    assert_eq!(effect_texture(&ParticleEffect::default()), None);
}

#[test]
fn effect_texture_treats_a_nil_id_as_no_texture() {
    // A nil id is not an asset to chase through the server; it means the
    // emitter keeps the default white.
    let mut effect = ParticleEffect::default();
    effect.render.texture = AssetRef::new(AssetId::NIL);
    assert_eq!(effect_texture(&effect), None);
}

#[test]
fn resolve_effect_texture_needs_a_resolved_effect() {
    // A nil effect reference is never chased, and an unresolvable one (no
    // asset server / not loaded) yields no texture rather than panicking:
    // the emitter simply draws the default white this frame.
    let world = World::new();
    assert_eq!(
        resolve_effect_texture(&world, AssetRef::<ParticleEffect>::new(AssetId::NIL)),
        None
    );
    assert_eq!(
        resolve_effect_texture(&world, AssetRef::<ParticleEffect>::new(AssetId::new())),
        None
    );
}

#[test]
fn texture_collection_skips_emitters_with_unresolved_effects() {
    // The upload walk must tolerate an emitter whose effect has not loaded
    // yet (or has no asset server at all) and simply ask for nothing.
    let mut world = World::new();
    crate::test_support::components::register_view(&mut world);
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    let entity = world.spawn();
    world.add_component(entity, TestCpuSystem::from_ref(AssetRef::new(AssetId::new())));
    let mut wanted = vec![AssetId::new()];
    collect_authored_texture_ids(&world, &mut wanted);
    assert!(wanted.is_empty(), "collection clears and finds nothing");
}

#[test]
fn authored_texture_selects_its_own_bind_group_over_the_default() {
    // The draw-side half of the miss: the CPU pass bound the default white
    // ONCE for the whole pass, outside the per-emitter loop, so an emitter
    // could never sample its own texture. The per-emitter selection must
    // pick the authored texture's bind group when it is uploaded.
    let authored = AssetId::new();
    let mut built = HashMap::new();
    built.insert(authored, "authored");
    assert_eq!(
        *select_texture_bind_group(Some(authored), &built, &"default"),
        "authored",
        "an emitter with an uploaded texture must bind that texture"
    );
    assert_eq!(
        *select_texture_bind_group(None, &built, &"default"),
        "default",
        "an emitter with no authored texture keeps the 1x1 white"
    );
    assert_eq!(
        *select_texture_bind_group(Some(AssetId::new()), &built, &"default"),
        "default",
        "an authored texture that is still loading falls back to white, \
             so the emitter still draws"
    );
}

#[test]
fn particle_textures_upload_as_srgb() {
    // Particle art is color content: the sample must decode to linear before
    // the shader multiplies it by the (linear) instance tint, exactly like
    // the default white texture does.
    assert_eq!(
        acacia_render::texture_upload::image_texture_format(
            acacia_image::ImageFormat::Rgba8,
            acacia_core::TextureColorSpace::Srgb
        ),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(
        acacia_render::texture_upload::image_texture_format(
            acacia_image::ImageFormat::Bc7,
            acacia_core::TextureColorSpace::Srgb
        ),
        acacia_rhi::TextureFormat::Bc7RgbaUnormSrgb
    );
}

#[test]
fn compressed_particle_texture_mips_round_up_to_block_size() {
    // write_texture rejects a copy that is not a whole number of blocks; the
    // small mips of a BC7 chain are logically smaller than one 4x4 block.
    let extent = acacia_render::texture_upload::block_aligned_copy_extent(acacia_image::ImageFormat::Bc7, 3, 1);
    assert_eq!((extent.width, extent.height), (4, 4));
    let uncompressed = acacia_render::texture_upload::block_aligned_copy_extent(acacia_image::ImageFormat::Rgba8, 3, 1);
    assert_eq!((uncompressed.width, uncompressed.height), (3, 1));
}

#[test]
fn texture_upload_no_op_without_gpu() {
    let mut world = World::new();
    prepare_vfx_particle_textures_system(&mut world);
    assert!(world.get_resource::<VfxParticleTextures>().is_none());
}

#[test]
fn feature_ids_and_slots() {
    let f = AcaciaVfxBillboardFeature::new();
    assert_eq!(f.id(), "acacia::vfx_billboard");
    assert!(
        f.produces()
            .contains(&PipelineSlot::Color(VFX_COLOR_TARGET.to_string()))
    );
    assert!(
        f.produces()
            .contains(&PipelineSlot::Depth(VFX_OUTPUT_DEPTH_TARGET.to_string()))
    );
}

#[test]
fn feature_defaults_to_swapchain_target() {
    // The default target is the graph output (swapchain), NOT "hdr": in a
    // pure-2D pipeline nothing composites an "hdr" texture to the screen,
    // so the billboard pass must write the presentable target like the
    // sprite/tilemap passes or particles are never visible.
    let f = AcaciaVfxBillboardFeature::new();
    assert_eq!(f.target(), acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
    assert_eq!(VFX_COLOR_TARGET, acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
    assert!(f.produces().contains(&PipelineSlot::Color(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT.to_string()
    )));
}

#[test]
fn feature_with_target_overrides_color_slot() {
    // The 3D/HDR path opts into the material tonemap chain via with_target.
    let f = AcaciaVfxBillboardFeature::with_target(VFX_HDR_COLOR_TARGET);
    assert_eq!(f.target(), "hdr");
    assert!(
        f.produces()
            .contains(&PipelineSlot::Color(VFX_HDR_COLOR_TARGET.to_string()))
    );
    // The feature ensures depth exists regardless of its color target.
    assert!(
        f.produces()
            .contains(&PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string()))
    );
}

#[test]
fn billboard_target_resource_defaults_to_swapchain() {
    assert_eq!(
        VfxBillboardTarget::default().target,
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT
    );
    assert_eq!(VfxBillboardTarget::new("hdr").target, "hdr");
}

#[test]
fn billboard_color_format_follows_target() {
    // Headless world (no FrameTarget): swapchain target falls back to the
    // settings hdr_format; an explicit offscreen target also uses hdr_format.
    let mut world = World::new();
    let settings = RenderTargetSettings::default();
    assert_eq!(
        billboard_color_format(&world, acacia_render::FRAME_TARGET_GRAPH_OUTPUT),
        settings.hdr_format,
        "no FrameTarget -> fall back to hdr_format for the swapchain target"
    );
    assert_eq!(
        billboard_color_format(&world, VFX_HDR_COLOR_TARGET),
        settings.hdr_format,
        "an offscreen HDR target uses hdr_format"
    );

    world.insert_resource(acacia_render::FrameTarget::imported(
        acacia_render::FrameTargetKind::Test,
        acacia_gpu::GpuTextureId::PLACEHOLDER,
        64,
        64,
        acacia_rhi::TextureFormat::Bgra8UnormSrgb,
    ));
    assert_eq!(
        billboard_color_format(&world, acacia_render::FRAME_TARGET_GRAPH_OUTPUT),
        acacia_rhi::TextureFormat::Bgra8UnormSrgb,
        "swapchain target follows FrameTarget::format"
    );
    assert_eq!(
        billboard_color_format(&world, VFX_HDR_COLOR_TARGET),
        settings.hdr_format,
        "offscreen target still uses hdr_format even with FrameTarget present"
    );
}

#[test]
fn billboard_feature_build_adds_vfx_billboard_pass() {
    let world = World::new();
    let mut graph = acacia_render::engine::RhiRenderGraph::new(64, 64);
    acacia_render::engine::run_feature_passes(&AcaciaVfxBillboardFeature::new(), &mut graph, &world);
    graph.set_output(VFX_COLOR_TARGET);
    let compiled = graph.compile().unwrap();
    assert_eq!(
        acacia_render::debug::compiled_pass_names(&graph, &compiled),
        ["vfx_billboard"]
    );
}

mod draw_order;
mod draw_uniforms;

#[test]
fn particle_pipelines_match_the_sample_count_of_their_color_attachment() {
    let frame = acacia_render::FrameTargetDescriptor::game_view(64, 64);
    let mut world = World::new();
    for samples in [1, 4] {
        world.insert_resource(RenderTargetSettings {
            sample_count: samples,
            ..Default::default()
        });
        world.insert_resource(VfxBillboardTarget::new(VFX_HDR_COLOR_TARGET));
        assert_eq!(target_formats(&world).2, samples);
        world.insert_resource(VfxBillboardTarget::default());
        assert_eq!(
            target_formats(&world).2,
            frame.sample_count,
            "presentable particle pipelines must match the frame attachment"
        );
    }
}

#[test]
fn pipeline_batch_and_not_ready_distinguish_pending_from_fatal_errors() {
    let not_ready = || ShaderError::Gpu(GpuError::PipelineNotReady);
    let fatal = || ShaderError::PackageNotFound {
        shader: "missing".into(),
        defines: String::new(),
    };

    assert!(is_pipeline_not_ready(&not_ready()));
    assert!(!is_pipeline_not_ready(&fatal()));
    assert!(!is_pipeline_not_ready(&ShaderError::Gpu(GpuError::ShaderCompilation(
        "bad".into()
    ),)));

    let mut ready_batch = PipelineBatch::new();
    assert_eq!(ready_batch.take(Ok::<_, ShaderError>(1u32)), Some(1));
    assert_eq!(ready_batch.take(Ok::<_, ShaderError>(2u32)), Some(2));
    assert!(ready_batch.finish().is_ok());

    let mut pending_batch = PipelineBatch::new();
    assert_eq!(pending_batch.take(Ok::<_, ShaderError>(1u32)), Some(1));
    assert_eq!(pending_batch.take(Err::<u32, _>(not_ready())), None);
    let err = pending_batch.finish().expect_err("pending batch returns error");
    assert!(is_pipeline_not_ready(&err));

    let mut pending_then_fatal = PipelineBatch::new();
    assert_eq!(pending_then_fatal.take(Err::<u32, _>(not_ready())), None);
    assert_eq!(pending_then_fatal.take(Err::<u32, _>(fatal())), None);
    assert!(matches!(
        pending_then_fatal.finish(),
        Err(ShaderError::PackageNotFound { .. })
    ));

    let mut fatal_then_pending = PipelineBatch::new();
    assert_eq!(fatal_then_pending.take(Err::<u32, _>(fatal())), None);
    assert_eq!(fatal_then_pending.take(Err::<u32, _>(not_ready())), None);
    assert!(matches!(
        fatal_then_pending.finish(),
        Err(ShaderError::PackageNotFound { .. })
    ));
}

#[test]
fn unreferenced_textures_returns_only_stale_entries() {
    let keep = AssetId::new();
    let stale = AssetId::new();
    let tex = GpuTextureId::from_parts(1, 1).unwrap();
    let mut cache = VfxParticleTextures::new();
    cache.entries.insert(keep, tex);
    cache.entries.insert(stale, tex);

    assert_eq!(unreferenced_textures(&cache, &[keep]), vec![stale]);
}
