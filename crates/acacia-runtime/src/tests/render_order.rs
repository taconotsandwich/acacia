//! The order the runtime's players, and the default renderers applied to
//! them, draw their features in. Every feature names the render pass event
//! it draws at and its order there, so these lists are where those put each
//! built-in feature. The UI a 2D player draws on the frame draws after the
//! immediate overlay, with or without a composite pass.
//!
//! A list names each feature by its id without the `acacia::` prefix, marked
//! `(off)` when the pipeline holds it turned off.

use acacia_render::config::apply_authored_pipeline;
use acacia_render::{AcaciaRenderer, AcaciaRendererConfig, CameraRenderers, CameraSourceKind};

use super::*;

/// The packages every player here holds besides its own.
const BASE: [&str; 3] = ["acacia-core", "acacia-input", "acacia-rendering"];

/// The packages of a player drawing 2D and 3D cameras, with post and UI.
const MIXED: [&str; 4] = ["acacia-rendering2d", "acacia-rendering3d", "acacia-post", "acacia-ui"];

/// The packages of a player drawing 2D and 3D cameras with every package
/// that adds a feature a renderer can name.
const MIXED_FULL: [&str; 6] = [
    "acacia-rendering2d",
    "acacia-rendering3d",
    "acacia-post",
    "acacia-ui",
    "acacia-terrain3d",
    "acacia-particles3d",
];

/// A player of [`BASE`] and `packages`, composed as the runtime composes one
/// up to its render pipeline, without a device.
fn composed(packages: &[&str]) -> App {
    let config = runtime_config_with_packages(&[&BASE[..], packages].concat());
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut app, &config);
    if config.is_2d_only() {
        plugins::render::add_post_plugins(&mut app, &config);
        plugins::packages::apply_runtime_config(&mut app, &config);
        plugins::tail::add_2d_tail_plugins(&mut app, &config);
    } else {
        plugins::render::add_platform_plugins_after_gpu(&mut app, &config);
    }
    app
}

/// The features of `pipeline` in the order they draw in.
fn drawn(pipeline: &AcaciaRenderer) -> Vec<String> {
    pipeline
        .feature_info()
        .iter()
        .map(|feature| {
            let id = feature.id.strip_prefix("acacia::").unwrap_or(feature.id);
            if feature.enabled {
                id.to_owned()
            } else {
                format!("{id}(off)")
            }
        })
        .collect()
}

/// The features the live pipeline of `app` draws.
fn live(app: &App) -> Vec<String> {
    drawn(&app.world.resource::<AcaciaRenderer>())
}

/// The features of `list`, written as the lists here write them.
fn listed(list: &str) -> Vec<&str> {
    list.split_whitespace().collect()
}

/// The features a player of `packages` draws once `renderer` applies to it.
fn applied(packages: &[&str], renderer: &str) -> Vec<String> {
    let mut app = composed(packages);
    let renderer = AcaciaRendererConfig::from_toml(renderer).expect("the renderer parses");
    apply_authored_pipeline(&mut app.world, &renderer).expect("the renderer applies");
    live(&app)
}

/// The shadow and light-cluster entries every default 3D renderer opens with.
const DEFAULT_LIGHTING: &str = r#"
[[features]]
id = "acacia::shadow"
[features.settings]
atlas_size = 2048
cascade_count = 4
max_distance = 100.0
depth_bias = 0.005
slope_bias = 1.5
normal_bias = 0.02
filter = 1
cascade_split_lambda = 0.5
quality = 1

[[features]]
id = "acacia::light_clusters"
[features.settings]
tile_size = 16
cluster_count_z = 24
max_lights_per_cluster = 64
"#;

/// A renderer of `asset_type` that opens with `head` and names each of `ids`
/// with its default settings.
fn naming(asset_type: &str, head: &str, ids: &[&str]) -> String {
    let mut renderer = format!("type = \"{asset_type}\"\n{head}\n");
    for id in ids {
        renderer.push_str(&format!("[[features]]\nid = \"acacia::{id}\"\n"));
    }
    renderer
}

/// The default 3D renderer `AcaciaRenderer3DAsset` writes for the rendering
/// path `path`, with or without its UI.
fn default_3d(path: i64, ui: bool) -> String {
    let mut ids = Vec::new();
    if path == 2 {
        ids.extend(["gbuffer", "deferred_lighting"]);
    }
    ids.extend(["opaque", "sky", "transparent"]);
    let mut renderer = naming(
        "AcaciaRenderer3DAsset",
        &format!("rendering_path = {path}\n{DEFAULT_LIGHTING}"),
        &ids,
    );
    renderer.push_str("[[features]]\nid = \"acacia::tonemap\"\n[features.settings]\ncontrast = 1.0\n");
    let ui = if ui {
        &["ui_world_space", "ui_screen_camera", "ui_overlay", "composite"][..]
    } else {
        &["composite"][..]
    };
    for id in ui {
        renderer.push_str(&format!("[[features]]\nid = \"acacia::{id}\"\n"));
    }
    renderer
}

/// The default 2D renderer `AcaciaRenderer2DAsset` writes, with or without
/// its UI.
fn default_2d(ui: bool) -> String {
    let ids = if ui {
        &["sprites", "ui_world_space", "composite", "ui_overlay"][..]
    } else {
        &["sprites", "composite"][..]
    };
    naming("AcaciaRenderer2DAsset", "settings = { isometric_angle = 45.0 }", ids)
}

#[test]
fn each_player_draws_its_features_in_order() {
    let mixed = [&MIXED[..], &["acacia-particles2d", "acacia-particles3d"]].concat();
    let mixed_lit = [&MIXED[..], &["acacia-lighting2d"]].concat();
    for (packages, list) in [
        (
            &["acacia-rendering3d"][..],
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build object_motion sky scene_color_copy forward_transmissive transparent ssr_scene_history
             exposure immediate_depth temporal_anti_aliasing tonemap world_text composite immediate_overlay",
        ),
        (
            &["acacia-rendering3d", "acacia-post", "acacia-ui"][..],
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build object_motion sky scene_color_copy forward_transmissive transparent ssr_scene_history
             exposure immediate_depth temporal_anti_aliasing tonemap ui_world_space world_text ui_screen_camera
             ui_overlay composite immediate_overlay",
        ),
        (
            &[
                "acacia-rendering3d",
                "acacia-post",
                "acacia-ui",
                "acacia-particles3d",
                "acacia-terrain3d",
                "acacia-water",
                "acacia-environment3d",
            ][..],
            "skinned_mesh_deform shadow terrain_shadow reflection_probes light_clusters opaque_compaction gbuffer
             phase1_depth_copy hiz_build gbuffer_phase2 depth_normal_prepass(off) terrain_gbuffer deferred_lighting
             opaque forward_opaque_pbr forward_hiz_build terrain_forward object_motion sky scene_color_copy
             forward_transmissive transparent ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap
             ui_world_space world_text ui_screen_camera ui_overlay composite immediate_overlay terrain_debug_lod
             vfx_billboard",
        ),
        (
            &mixed[..],
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build object_motion sky scene_color_copy forward_transmissive transparent world_sprites
             ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap sprites ui_world_space world_text
             ui_screen_camera ui_overlay composite immediate_overlay vfx_billboard",
        ),
        (
            &mixed_lit[..],
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build object_motion sky scene_color_copy forward_transmissive transparent world_sprites
             ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap sprites light2d ui_world_space
             world_text ui_screen_camera ui_overlay composite immediate_overlay",
        ),
        (
            &["acacia-rendering2d", "acacia-post"][..],
            "sprites tonemap world_text composite immediate_overlay",
        ),
        (
            &["acacia-rendering2d", "acacia-ui", "acacia-particles2d"][..],
            "sprites immediate_overlay ui_world_space world_text ui_screen_camera ui_overlay",
        ),
        (&["acacia-rendering2d"][..], "sprites immediate_overlay world_text"),
        (
            &[
                "acacia-rendering2d",
                "acacia-post",
                "acacia-lighting2d",
                "acacia-ui",
                "acacia-particles2d",
            ][..],
            "sprites light2d immediate_overlay ui_world_space world_text ui_screen_camera ui_overlay",
        ),
        (
            &["acacia-rendering2d", "acacia-lighting2d", "acacia-ui"][..],
            "sprites light2d immediate_overlay ui_world_space world_text ui_screen_camera ui_overlay",
        ),
        (
            &["acacia-ui"][..],
            "immediate_overlay ui_world_space world_text ui_screen_camera ui_overlay",
        ),
        (
            &["acacia-ui", "acacia-post"][..],
            "immediate_overlay ui_world_space world_text ui_screen_camera ui_overlay",
        ),
    ] {
        assert_eq!(live(&composed(packages)), listed(list), "{packages:?}");
    }
}

#[test]
fn a_mixed_player_draws_its_2d_cameras_in_order() {
    let mixed = [&MIXED[..], &["acacia-particles2d", "acacia-particles3d"]].concat();
    let mixed_lit = [&MIXED[..], &["acacia-lighting2d"]].concat();
    for (packages, list) in [
        (
            &mixed[..],
            "sprites vfx_billboard ui_world_space ui_screen_camera ui_overlay",
        ),
        (
            &mixed_lit[..],
            "sprites light2d ui_world_space ui_screen_camera ui_overlay",
        ),
    ] {
        let app = composed(packages);
        let renderers = app.world.resource::<CameraRenderers>();
        let camera_2d = renderers
            .kind_renderer(CameraSourceKind::Camera2D)
            .expect("a mixed player draws its 2D cameras through their own renderer");
        assert_eq!(drawn(camera_2d), listed(list), "{packages:?}");
    }
}

/// The UI drawn on the frame draws at the last event, after the overlay of
/// immediate draws, with or without a composite pass before them.
#[test]
fn a_2d_player_draws_the_frame_ui_after_the_immediate_overlay() {
    let player = composed(&["acacia-rendering2d", "acacia-post", "acacia-ui", "acacia-particles2d"]);
    assert_eq!(
        live(&player),
        listed("sprites tonemap ui_world_space world_text ui_screen_camera composite immediate_overlay ui_overlay")
    );
}

#[test]
fn the_default_3d_renderers_keep_the_order_of_the_player() {
    let with_ui = ["acacia-rendering3d", "acacia-post", "acacia-ui"];
    let forward = listed(
        "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer(off)
         phase1_depth_copy(off) hiz_build(off) gbuffer_phase2(off) depth_normal_prepass(off) deferred_lighting(off)
         opaque forward_opaque_pbr forward_hiz_build object_motion sky scene_color_copy forward_transmissive
         transparent ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap ui_world_space world_text
         ui_screen_camera ui_overlay composite immediate_overlay",
    );
    assert_eq!(applied(&with_ui, &default_3d(0, true)), forward);
    assert_eq!(applied(&with_ui, &default_3d(1, true)), forward);
    assert_eq!(
        applied(&with_ui, &default_3d(2, true)),
        listed(
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build(off) object_motion sky scene_color_copy forward_transmissive transparent
             ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap ui_world_space world_text
             ui_screen_camera ui_overlay composite immediate_overlay"
        )
    );

    let without_ui = ["acacia-rendering3d", "acacia-post"];
    let forward = listed(
        "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer(off)
         phase1_depth_copy(off) hiz_build(off) gbuffer_phase2(off) depth_normal_prepass(off) deferred_lighting(off)
         opaque forward_opaque_pbr forward_hiz_build object_motion sky scene_color_copy forward_transmissive
         transparent ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap world_text composite
         immediate_overlay",
    );
    assert_eq!(applied(&without_ui, &default_3d(0, false)), forward);
    assert_eq!(applied(&without_ui, &default_3d(1, false)), forward);
    assert_eq!(
        applied(&without_ui, &default_3d(2, false)),
        listed(
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build(off) object_motion sky scene_color_copy forward_transmissive transparent
             ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap world_text composite
             immediate_overlay"
        )
    );
}

#[test]
fn the_default_2d_renderers_draw_the_frame_ui_after_the_immediate_overlay() {
    assert_eq!(
        applied(&["acacia-rendering2d", "acacia-post", "acacia-ui"], &default_2d(true)),
        listed("sprites tonemap ui_world_space world_text ui_screen_camera composite immediate_overlay ui_overlay")
    );
    assert_eq!(
        applied(&["acacia-rendering2d", "acacia-post"], &default_2d(false)),
        listed("sprites tonemap world_text composite immediate_overlay")
    );
}

#[test]
fn the_default_renderers_keep_the_order_of_a_mixed_player() {
    let lit = [&MIXED[..], &["acacia-lighting2d"]].concat();
    for (packages, renderer, list) in [
        (
            &MIXED[..],
            default_2d(true),
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build object_motion sky scene_color_copy forward_transmissive transparent world_sprites
             ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap sprites ui_world_space world_text
             ui_screen_camera ui_overlay composite immediate_overlay",
        ),
        (
            &MIXED[..],
            default_3d(2, true),
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build(off) object_motion sky scene_color_copy forward_transmissive transparent world_sprites
             ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap sprites ui_world_space world_text
             ui_screen_camera ui_overlay composite immediate_overlay",
        ),
        (
            &lit[..],
            default_2d(true),
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer phase1_depth_copy
             hiz_build gbuffer_phase2 depth_normal_prepass(off) deferred_lighting opaque forward_opaque_pbr
             forward_hiz_build object_motion sky scene_color_copy forward_transmissive transparent world_sprites
             ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap sprites light2d ui_world_space
             world_text ui_screen_camera ui_overlay composite immediate_overlay",
        ),
        (
            &lit[..],
            default_3d(0, true),
            "skinned_mesh_deform shadow reflection_probes light_clusters opaque_compaction gbuffer(off)
             phase1_depth_copy(off) hiz_build(off) gbuffer_phase2(off) depth_normal_prepass(off) deferred_lighting(off)
             opaque forward_opaque_pbr forward_hiz_build object_motion sky scene_color_copy forward_transmissive
             transparent world_sprites ssr_scene_history exposure immediate_depth temporal_anti_aliasing tonemap
             sprites light2d ui_world_space world_text ui_screen_camera ui_overlay composite immediate_overlay",
        ),
    ] {
        assert_eq!(applied(packages, &renderer), listed(list), "{packages:?} {renderer}");
    }
}

/// Each feature a renderer adds draws at its own event, between the features
/// the player already draws.
#[test]
fn a_renderer_naming_every_feature_draws_each_at_its_event() {
    let every_3d = [
        "shadow",
        "light_clusters",
        "gbuffer",
        "depth_copy",
        "decal",
        "ssao",
        "contact_shadow",
        "deferred_lighting",
        "subsurface",
        "opaque",
        "volumetric",
        "sky",
        "transparent",
        "depth_of_field",
        "temporal_anti_aliasing",
        "motion_blur",
        "bloom",
        "color_grading",
        "tonemap",
        "sprites",
        "ui_world_space",
        "ui_screen_camera",
        "ui_overlay",
        "anti_aliasing",
        "composite",
    ];
    assert_eq!(
        applied(
            &MIXED_FULL,
            &naming("AcaciaRenderer3DAsset", "rendering_path = 2", &every_3d)
        ),
        listed(
            "skinned_mesh_deform shadow terrain_shadow reflection_probes light_clusters opaque_compaction gbuffer
             phase1_depth_copy hiz_build gbuffer_phase2 depth_normal_prepass(off) terrain_gbuffer depth_copy decal ssao
             contact_shadow deferred_lighting subsurface opaque forward_opaque_pbr forward_hiz_build(off)
             terrain_forward(off) object_motion volumetric sky scene_color_copy forward_transmissive transparent
             depth_of_field world_sprites ssr_scene_history exposure immediate_depth temporal_anti_aliasing motion_blur
             bloom color_grading tonemap sprites ui_world_space world_text ui_screen_camera ui_overlay anti_aliasing
             composite immediate_overlay terrain_debug_lod vfx_billboard"
        )
    );

    let every_2d = [
        "sprites",
        "bloom",
        "color_grading",
        "tonemap",
        "ui_world_space",
        "ui_screen_camera",
        "anti_aliasing",
        "composite",
        "ui_overlay",
    ];
    assert_eq!(
        applied(&MIXED_FULL, &naming("AcaciaRenderer2DAsset", "", &every_2d)),
        listed(
            "skinned_mesh_deform shadow terrain_shadow reflection_probes light_clusters opaque_compaction gbuffer
             phase1_depth_copy hiz_build gbuffer_phase2 depth_normal_prepass(off) terrain_gbuffer deferred_lighting
             opaque forward_opaque_pbr forward_hiz_build terrain_forward object_motion sky scene_color_copy
             forward_transmissive transparent world_sprites ssr_scene_history exposure immediate_depth
             temporal_anti_aliasing bloom color_grading tonemap sprites ui_world_space world_text ui_screen_camera
             ui_overlay anti_aliasing composite immediate_overlay terrain_debug_lod vfx_billboard"
        )
    );
    assert_eq!(
        applied(
            &["acacia-rendering2d", "acacia-post", "acacia-ui"],
            &naming("AcaciaRenderer2DAsset", "", &every_2d)
        ),
        listed(
            "sprites bloom color_grading tonemap ui_world_space world_text ui_screen_camera anti_aliasing composite
             immediate_overlay ui_overlay"
        )
    );
}

/// Assembling a 2D+post or mixed 3D+2D+light2d player produces the same live
/// and Camera2D feature order whether 2D/light2d plugins register before or
/// after post and 3D plugins.
#[test]
fn assembling_reconciles_render2d_and_light2d_order_regardless_of_plugin_order() {
    use acacia_render::config::assemble_default_renderers;

    // 2D + post (unlit): render2d before post vs post before render2d.
    let config_2d = runtime_config_with_packages(&[&BASE[..], &["acacia-rendering2d", "acacia-post"]].concat());
    let mut standard_2d = App::new();
    standard_2d.add_plugins(acacia_app::MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut standard_2d, &config_2d);
    plugins::render::add_post_plugins(&mut standard_2d, &config_2d);
    plugins::packages::apply_runtime_config(&mut standard_2d, &config_2d);
    assemble_default_renderers(&mut standard_2d.world).unwrap();

    let mut reversed_2d = App::new();
    reversed_2d.add_plugins(acacia_app::MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut reversed_2d, &config_2d);
    plugins::packages::apply_runtime_config(&mut reversed_2d, &config_2d);
    plugins::render::add_post_plugins(&mut reversed_2d, &config_2d);
    assemble_default_renderers(&mut reversed_2d.world).unwrap();

    assert_eq!(live(&reversed_2d), live(&standard_2d));
    assert_eq!(
        live(&reversed_2d),
        listed("sprites tonemap composite immediate_overlay")
    );

    // Mixed 3D + 2D + light2d (without UI): 2D+light2d plugins before 3D vs after 3D.
    let config_mixed = runtime_config_with_packages(
        &[
            &BASE[..],
            &[
                "acacia-rendering2d",
                "acacia-rendering3d",
                "acacia-post",
                "acacia-lighting2d",
            ],
        ]
        .concat(),
    );
    let mut standard_mixed = App::new();
    standard_mixed.add_plugins(acacia_app::MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut standard_mixed, &config_mixed);
    plugins::render::add_platform_plugins_after_gpu(&mut standard_mixed, &config_mixed);
    assemble_default_renderers(&mut standard_mixed.world).unwrap();

    let mut reversed_mixed = App::new();
    reversed_mixed.add_plugins(acacia_app::MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut reversed_mixed, &config_mixed);
    reversed_mixed.add_plugin(acacia_render2d::RenderPlugin2D);
    reversed_mixed.add_plugin(acacia_render2d::InterleavedCamera2DPlugin);
    reversed_mixed.add_plugin(acacia_light2d::LightPlugin2D);
    reversed_mixed.add_plugin(acacia_material::UnlitPlugin);
    reversed_mixed.add_plugin(acacia_material::LitPlugin);
    reversed_mixed.add_plugin(acacia_material::PbrPlugin);
    reversed_mixed.add_plugin(acacia_line::LinePlugin);
    assemble_default_renderers(&mut reversed_mixed.world).unwrap();

    assert_eq!(live(&reversed_mixed), live(&standard_mixed));
    assert_eq!(
        drawn(
            reversed_mixed
                .world
                .resource::<CameraRenderers>()
                .kind_renderer(CameraSourceKind::Camera2D)
                .unwrap()
        ),
        drawn(
            standard_mixed
                .world
                .resource::<CameraRenderers>()
                .kind_renderer(CameraSourceKind::Camera2D)
                .unwrap()
        )
    );
}
