#![cfg(feature = "lighting-2d")]

//! Phase 3 contract: when `Light2DActive` is in the world the sprite render
//! feature declares the `sprite_normal` MRT attachment; when it's absent the
//! sprite pass behaves byte-identical to pre-Phase-3 (single color target).
//!
//! Tests run headless against the `RenderGraph` only — no GPU adapter
//! required.

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_image::Image;
use acacia_light2d::{Light2DActive, Light2DPlugin};
use acacia_loader::Handle;
use acacia_node::NodePlugin;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render2d::{
    AlphaMode, SpriteNormalMapBindings, SpritePlugin, SpriteRenderFeature, SPRITE_NORMAL_TARGET,
};

#[test]
fn sprite_normal_absent_without_light2d_active() {
    // Plain sprite pipeline, no Light2DActive in world — the graph must
    // not declare `sprite_normal`.
    let world = World::new();
    let mut graph = RenderGraph::new(128, 128);

    let feature = SpriteRenderFeature::with_target("hdr");
    feature.build(&mut graph, &world);

    assert!(
        !graph.has_resource(SPRITE_NORMAL_TARGET),
        "without Light2DActive, the sprite pass must not declare {SPRITE_NORMAL_TARGET}"
    );
    assert!(
        graph.has_resource("hdr"),
        "color target must always be declared"
    );
}

#[test]
fn sprite_normal_declared_when_light2d_active_present() {
    let mut world = World::new();
    world.insert_resource(Light2DActive);
    let mut graph = RenderGraph::new(128, 128);

    let feature = SpriteRenderFeature::with_target("hdr");
    feature.build(&mut graph, &world);

    assert!(
        graph.has_resource(SPRITE_NORMAL_TARGET),
        "with Light2DActive, the sprite pass must declare {SPRITE_NORMAL_TARGET}"
    );
    // The color target must also still exist — opt-in lighting doesn't
    // displace the color attachment.
    assert!(
        graph.has_resource("hdr"),
        "color target must still be declared in lit mode"
    );
}

#[test]
fn frame_prep_resolves_normal_handle_via_bindings_resource() {
    // Build a sprite-with-normal-map carry path through `CollectedSprite` →
    // `build_prepared_atlases` (via the public re-export). This is a unit
    // exercise of the resolver, separate from the render-graph test above.
    use acacia_render2d::{CollectedSprite, SpriteInstance};

    let atlas = AssetId::new();
    let normal_image_id = AssetId::new();
    let normal_handle = Handle::<Image>::new(normal_image_id);
    let sprite_with_normal = CollectedSprite {
        sort_key: 0,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
        },
        atlas_asset: atlas,
        atlas_texture: Some(TextureHandle::PLACEHOLDER),
        atlas_alpha_mode: AlphaMode::Premultiplied,
        normal_map: Some(normal_handle),
        normal_texture: None,
    };

    let sprite_without_normal = CollectedSprite {
        sort_key: 1,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
        },
        atlas_asset: atlas,
        atlas_texture: Some(TextureHandle::PLACEHOLDER),
        atlas_alpha_mode: AlphaMode::Premultiplied,
        normal_map: None,
        normal_texture: None,
    };

    // Bindings carries the Image → TextureHandle mapping. The test populates
    // the map directly instead of running the GPU upload system.
    let mut bindings = SpriteNormalMapBindings::new();
    let known_normal_texture = TextureHandle::PLACEHOLDER;
    bindings.insert(normal_image_id, known_normal_texture);

    // The first sprite has a normal map → its handle gets resolved.
    let prepared = acacia_render2d::frame_prep::build_prepared_atlases_for_test(
        &[sprite_with_normal],
        &[atlas],
        Some(&bindings),
    );
    assert_eq!(prepared.len(), 1);
    assert_eq!(
        prepared[0].normal_texture,
        Some(known_normal_texture),
        "sprite with normal_map should resolve to the binding map's TextureHandle"
    );

    // The second sprite has no normal map → falls back to None (renderer
    // uses default-normal at draw time).
    let prepared = acacia_render2d::frame_prep::build_prepared_atlases_for_test(
        &[sprite_without_normal],
        &[atlas],
        Some(&bindings),
    );
    assert_eq!(prepared.len(), 1);
    assert!(
        prepared[0].normal_texture.is_none(),
        "sprite without normal_map should produce normal_texture = None; \
         the render feature substitutes the default-normal at draw time"
    );
}

#[test]
fn full_plugin_path_no_light2d_omits_sprite_normal() {
    // Build an App with only SpritePlugin — no Light2DPlugin → no
    // Light2DActive resource → sprite pass writes single color target.
    let mut app = App::new();
    app.add_plugin(SpritePlugin);

    let mut graph = RenderGraph::new(128, 128);
    let feature = SpriteRenderFeature::with_target("hdr");
    feature.build(&mut graph, &app.world);

    assert!(
        !graph.has_resource(SPRITE_NORMAL_TARGET),
        "SpritePlugin alone must not declare {SPRITE_NORMAL_TARGET} — \
         Light2DPlugin is opt-in"
    );
}

#[test]
fn full_plugin_path_with_light2d_declares_sprite_normal() {
    // Build an App with SpritePlugin + Light2DPlugin (the canonical
    // user-facing opt-in path). The plugin inserts Light2DActive at build
    // time; the sprite pass picks it up at graph-build time.
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(SpritePlugin);
    app.add_plugin(Light2DPlugin);

    assert!(
        app.world.get_resource::<Light2DActive>().is_some(),
        "Light2DPlugin should insert Light2DActive"
    );

    let mut graph = RenderGraph::new(128, 128);
    let feature = SpriteRenderFeature::with_target("hdr");
    feature.build(&mut graph, &app.world);

    assert!(
        graph.has_resource(SPRITE_NORMAL_TARGET),
        "With Light2DPlugin installed, sprite pass must declare {SPRITE_NORMAL_TARGET}"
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
        sort_key: 0,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
        },
        atlas_asset: atlas_a,
        atlas_texture: Some(TextureHandle::PLACEHOLDER),
        atlas_alpha_mode: AlphaMode::Premultiplied,
        normal_map: Some(Handle::<Image>::new(normal_id)),
        normal_texture: None,
    };
    let without_n = CollectedSprite {
        sort_key: 1,
        instance: SpriteInstance {
            affine2_row0: [0.0; 3],
            affine2_row1: [0.0; 3],
            region_uv: [0; 4],
            pivot: [0; 2],
            color: [0; 4],
            flags_atlas: 0,
        },
        atlas_asset: atlas_b,
        atlas_texture: Some(TextureHandle::PLACEHOLDER),
        atlas_alpha_mode: AlphaMode::Premultiplied,
        normal_map: None,
        normal_texture: None,
    };

    let mut bindings = SpriteNormalMapBindings::new();
    bindings.insert(normal_id, TextureHandle::PLACEHOLDER);

    let prepared = acacia_render2d::frame_prep::build_prepared_atlases_for_test(
        &[with_n, without_n],
        &[atlas_a, atlas_b],
        Some(&bindings),
    );
    assert_eq!(
        prepared.len(),
        2,
        "both atlases must end up in the prepared frame"
    );
    // First atlas is the lit one.
    assert_eq!(prepared[0].asset_id, atlas_a);
    assert!(prepared[0].normal_texture.is_some());
    // Second atlas has no normal.
    assert_eq!(prepared[1].asset_id, atlas_b);
    assert!(prepared[1].normal_texture.is_none());
}
