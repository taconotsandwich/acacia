//! Phase 3 contract: when `LightActive2D` is in the world the sprite render
//! feature declares the `sprite_normal` MRT attachment; when it's absent the
//! sprite pass behaves byte-identical to pre-Phase-3 (single color target).
//!
//! Tests run headless against the `RhiRenderGraph` only — no GPU adapter
//! required.

use acacia_app::App;
use acacia_core::AssetId;
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_image::Texture;
use acacia_light2d::{LightActive2D, LightPlugin2D};
use acacia_loader::Handle;
use acacia_node::NodePlugin;
use acacia_render::engine::RhiRenderGraph;
use acacia_render2d::{AcaciaSpritesFeature, SPRITE_NORMAL_TARGET, SpriteAlphaEncoding, SpritePlugin};

#[test]
fn sprite_normal_absent_without_light2d_active() {
    // Plain sprite pipeline, no LightActive2D in world — the graph must
    // not declare `sprite_normal`.
    let world = World::new();
    let mut graph = RhiRenderGraph::new(128, 128);

    let feature = AcaciaSpritesFeature::with_target("hdr");
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    assert!(
        !graph.has_resource(SPRITE_NORMAL_TARGET),
        "without LightActive2D, the sprite pass must not declare {SPRITE_NORMAL_TARGET}"
    );
    assert!(graph.has_resource("hdr"), "color target must always be declared");
}

#[test]
fn sprite_normal_declared_when_light2d_active_present() {
    let mut world = World::new();
    world.insert_resource(LightActive2D);
    let mut graph = RhiRenderGraph::new(128, 128);

    let feature = AcaciaSpritesFeature::with_target("hdr");
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    assert!(
        graph.has_resource(SPRITE_NORMAL_TARGET),
        "with LightActive2D, the sprite pass must declare {SPRITE_NORMAL_TARGET}"
    );
    // The color target must also still exist — opt-in lighting doesn't
    // displace the color attachment.
    assert!(
        graph.has_resource("hdr"),
        "color target must still be declared in lit mode"
    );
}

#[test]
fn full_plugin_path_no_light2d_omits_sprite_normal() {
    // Build an App with only SpritePlugin — no LightPlugin2D → no
    // LightActive2D resource → sprite pass writes single color target.
    let mut app = App::new();
    app.add_plugin(SpritePlugin);

    let mut graph = RhiRenderGraph::new(128, 128);
    let feature = AcaciaSpritesFeature::with_target("hdr");
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &app.world);

    assert!(
        !graph.has_resource(SPRITE_NORMAL_TARGET),
        "SpritePlugin alone must not declare {SPRITE_NORMAL_TARGET} — \
         LightPlugin2D is opt-in"
    );
}

#[test]
fn full_plugin_path_with_light2d_declares_sprite_normal() {
    // Build an App with SpritePlugin + LightPlugin2D (the canonical
    // user-facing opt-in path). The plugin inserts LightActive2D at build
    // time; the sprite pass picks it up at graph-build time.
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(SpritePlugin);
    app.add_plugin(LightPlugin2D);

    assert!(
        app.world.get_resource::<LightActive2D>().is_some(),
        "LightPlugin2D should insert LightActive2D"
    );

    let mut graph = RhiRenderGraph::new(128, 128);
    let feature = AcaciaSpritesFeature::with_target("hdr");
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &app.world);

    assert!(
        graph.has_resource(SPRITE_NORMAL_TARGET),
        "With LightPlugin2D installed, sprite pass must declare {SPRITE_NORMAL_TARGET}"
    );
}

#[test]
fn frame_prep_both_sprites_land_in_prepared_frame() {
    // Spawn two sprites — one with normal, one without — and assert both
    // end up represented in the prepared frame's atlas list.
    use acacia_render2d::{CollectedSprite, SpriteInstance};

    let atlas_a = AssetId::new();
    let atlas_b = AssetId::new();
    let normal_id = AssetId::new();
    let with_n = CollectedSprite {
        entity: acacia_core::Entity::new(0, 0),
        sort_key: 0,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
            fill: [0; 4],
        },
        atlas_asset: atlas_a,
        atlas_texture: Some(GpuTextureId::PLACEHOLDER),
        atlas_alpha_mode: SpriteAlphaEncoding::Premultiplied,
        atlas_filter_mode: acacia_core::FilterMode::Nearest,
        normal_map: Some(Handle::<Texture>::new(normal_id)),
        normal_texture: None,
    };
    let without_n = CollectedSprite {
        entity: acacia_core::Entity::new(0, 0),
        sort_key: 1,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
            fill: [0; 4],
        },
        atlas_asset: atlas_b,
        atlas_texture: Some(GpuTextureId::PLACEHOLDER),
        atlas_alpha_mode: SpriteAlphaEncoding::Premultiplied,
        atlas_filter_mode: acacia_core::FilterMode::Linear,
        normal_map: None,
        normal_texture: None,
    };

    let prepared =
        acacia_render2d::frame_prep::build_prepared_atlases_for_test(&[with_n, without_n], &[atlas_a, atlas_b]);
    assert_eq!(prepared.len(), 2, "both atlases must end up in the prepared frame");
    assert_eq!(prepared[0].asset_id, atlas_a);
    assert_eq!(prepared[1].asset_id, atlas_b);
}
