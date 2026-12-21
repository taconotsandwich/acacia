use acacia_app::{App, Plugin};
use acacia_ecs::RenderLayers;
use acacia_gpu::GpuTextureId;
use acacia_rhi::TextureFormat;

use crate::debug::compiled_pass_names;
use crate::graph::RhiRenderGraph;
use crate::world_text::{
    AcaciaWorldTextFeature, TextRenderer, collect_visible_world_text_entries, font_asset_sync_system,
    world_text_prepare_system,
};
use crate::{CurrentRenderCamera, RenderCorePlugin, RenderTargetSettings};

#[test]
fn world_text_feature_adds_pass_unless_interleaved_and_filters_by_render_layers() {
    let mut app = App::new();
    RenderCorePlugin.build(&mut app);
    app.world.register_component::<RenderLayers>("RenderLayers");
    app.world.insert_resource(RenderTargetSettings::default());
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        TextRenderer {
            text: "Hello".into(),
            ..Default::default()
        },
    );
    app.world.add_component(entity, RenderLayers(1 << 2));
    font_asset_sync_system(&mut app.world);
    world_text_prepare_system(&mut app.world);

    // Filtered out by culling mask
    app.world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask: 1 << 0,
    });
    assert!(collect_visible_world_text_entries(&app.world).is_empty());

    // Visible to layer 2
    app.world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask: 1 << 2,
    });
    assert_eq!(collect_visible_world_text_entries(&app.world).len(), 1);

    let mut interleaved = RhiRenderGraph::new(64, 64);
    interleaved.import_texture("ldr", GpuTextureId::PLACEHOLDER);
    interleaved.add_pass("scene", |b| {
        b.write_color("ldr", TextureFormat::Rgba8Unorm);
    });
    interleaved.mark_world_text_interleaved();
    crate::engine::run_feature_passes(&AcaciaWorldTextFeature::new("ldr", false), &mut interleaved, &app.world);
    interleaved.set_output("ldr");
    let compiled = interleaved.compile().unwrap();
    assert_eq!(compiled_pass_names(&interleaved, &compiled), vec!["scene"]);

    let mut standalone = RhiRenderGraph::new(64, 64);
    standalone.import_texture("ldr", GpuTextureId::PLACEHOLDER);
    standalone.add_pass("scene", |b| {
        b.write_color("ldr", TextureFormat::Rgba8Unorm);
    });
    crate::engine::run_feature_passes(&AcaciaWorldTextFeature::new("ldr", false), &mut standalone, &app.world);
    standalone.set_output("ldr");
    let compiled = standalone.compile().unwrap();
    assert_eq!(compiled_pass_names(&standalone, &compiled), vec!["scene", "world_text"]);
}
