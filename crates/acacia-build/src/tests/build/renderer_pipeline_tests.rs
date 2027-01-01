// Renderer-pipeline bake validation: which authored render features a build may
// bake, and the packages it must enable to honor them at runtime. Included into
// the same `build::tests` module as `runtime_manifest_tests.rs`, so it reuses
// that fragment's `write_settings_file` / `decode_runtime_manifest` helpers.

const RENDERER_ASSET_ID: &str = "1b90585d-16a8-4d97-b2a2-816aa7b422bc";
const SPRITES_FEATURE_ID: &str = "a0a4fa2d-fd81-4db4-9feb-d4f8c8fce7c6";
const UI_OVERLAY_FEATURE_ID: &str = "d78501c8-6036-4ff5-9aba-40461c15663b";
const COMPOSITE_FEATURE_ID: &str = "83e9e13d-6e88-48ab-b164-c6d928ff0dc9";
const TONEMAP_FEATURE_ID: &str = "5c0a4a58-1f0e-4f6c-9d3a-2b7c1e4f8a91";
const BLOOM_FEATURE_ID: &str = "0f2d6b34-77c5-4c0e-8a1b-9d5e3f6a2c40";
const ANTI_ALIASING_FEATURE_ID: &str = "e41b8f92-3a6d-4c57-b0e8-71c2d9a45f6b";
const SECOND_RENDERER_2D_ID: &str = "6a3f1c88-0b5e-4d2a-9c71-2e8d4b6f0a13";
const RENDERER_3D_ID: &str = "c2d7e914-58ab-4f36-8e0d-7b1a9f3c5e62";

/// The registry entries every renderer fixture shares: the default 2D renderer
/// and each feature asset, as `(id, path, type_name)`.
fn renderer_project_assets() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            RENDERER_ASSET_ID,
            "rendering/default_renderer.acaciadata",
            "acacia.render.renderer2d",
        ),
        (
            SPRITES_FEATURE_ID,
            "rendering/feature_sprites.acaciadata",
            "acacia.render2d.spritesfeature",
        ),
        (
            UI_OVERLAY_FEATURE_ID,
            "rendering/feature_ui_overlay.acaciadata",
            "acacia.uipaint.uioverlayfeature",
        ),
        (
            COMPOSITE_FEATURE_ID,
            "rendering/feature_composite.acaciadata",
            "acacia.post.compositefeature",
        ),
        (
            TONEMAP_FEATURE_ID,
            "rendering/feature_tonemap.acaciadata",
            "acacia.post.tonemapfeature",
        ),
        (
            BLOOM_FEATURE_ID,
            "rendering/feature_bloom.acaciadata",
            "acacia.post.bloomfeature",
        ),
        (
            ANTI_ALIASING_FEATURE_ID,
            "rendering/feature_anti_aliasing.acaciadata",
            "acacia.post.antialiasingfeature",
        ),
    ]
}

/// Commit an import store for `target` whose registry holds `assets`.
fn write_renderer_registry(
    project_dir: &std::path::Path,
    assets: &[(&str, &str, &str)],
    target: &acacia_asset::ImportTarget,
) {
    let registry = assets
        .iter()
        .map(|(id, path, type_name)| {
            format!(
                "\n[[assets]]\nid = \"{id}\"\npath = \"assets/{path}\"\nkey = \"project://assets/{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
            )
        })
        .collect::<String>();
    let registry =
        acacia_asset::AssetRegistry::from_toml(&format!("schema = {FIXTURE_REGISTRY_SCHEMA}\n{registry}")).unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    *write.registry_mut() = registry;
    write.manifest_mut(target);
    write.commit().unwrap();
}

/// Author a Camera2D renderer project: a `<name>.acaprj` enabling `packages`, an
/// asset registry mapping every feature id, the feature `.acaciadata` files
/// (sprites, ui_overlay, composite, tonemap, bloom, anti_aliasing), and a
/// renderer that references the given `feature_ids`, selected as the project's
/// default 2D renderer.
fn write_2d_renderer_project(
    project_dir: &std::path::Path,
    packages: &str,
    feature_ids: &[&str],
    target: &acacia_asset::ImportTarget,
) {
    std::fs::write(
        project_dir.join("renderer-test.acaprj"),
        format!(
            r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = [{packages}]
"#
        ),
    )
    .unwrap();

    write_renderer_registry(project_dir, &renderer_project_assets(), target);

    write_settings_file(
        project_dir,
        "assets/rendering/feature_sprites.acaciadata",
        "type = \"acacia.render2d.spritesfeature\"\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_composite.acaciadata",
        "type = \"acacia.post.compositefeature\"\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_ui_overlay.acaciadata",
        "type = \"acacia.uipaint.uioverlayfeature\"\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_tonemap.acaciadata",
        "type = \"acacia.post.tonemapfeature\"\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_bloom.acaciadata",
        "type = \"acacia.post.bloomfeature\"\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_anti_aliasing.acaciadata",
        "type = \"acacia.post.antialiasingfeature\"\n",
    );

    let refs = feature_ids
        .iter()
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(", ");
    write_settings_file(
        project_dir,
        "assets/rendering/default_renderer.acaciadata",
        &format!("type = \"acacia.render.renderer2d\"\nfeature_assets = [{refs}]\n"),
    );

    write_settings_file(
        project_dir,
        "settings/project/render_pipeline.acaciadata",
        &format!(
            "type = \"acacia.render.renderpipeline\"\ndefault_camera2d_renderer = \"{RENDERER_ASSET_ID}\"\n"
        ),
    );
}

#[cfg(all(feature = "acacia-ui", feature = "scripting"))]
#[test]
fn renderer_pipeline_bakes_for_2d_build_with_ui_and_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\", \"acacia-script-cs\"",
        &[SPRITES_FEATURE_ID, UI_OVERLAY_FEATURE_ID],
        &test_target(),
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest.renderers.defaults == [RENDERER_ASSET_ID.parse::<AssetId>().unwrap()],
        "a 2D build authoring only sprites + ui_overlay should bake a renderer payload"
    );
}

#[cfg(all(feature = "acacia-ui", feature = "scripting"))]
#[test]
fn renderer_pipeline_rejects_feature_whose_package_is_absent() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\", \"acacia-script-cs\"",
        &[
            SPRITES_FEATURE_ID,
            COMPOSITE_FEATURE_ID,
            UI_OVERLAY_FEATURE_ID,
        ],
        &test_target(),
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let err = step_write_runtime_manifest(&ctx).unwrap_err();
    assert!(
        matches!(
            err,
            BuildError::ProjectRenderer(ref inner)
                if matches!(
                    inner.as_ref(),
                    acacia_render::config::ProjectRendererCompileError::CompileRenderer {
                        source: acacia_render::config::RenderConfigError::UnknownFeatureAssetType {
                            authored_type,
                            ..
                        },
                        ..
                    } if authored_type == "acacia.post.compositefeature"
                )
        ),
        "unexpected error: {err:?}"
    );
}

#[cfg(feature = "acacia-post")]
#[test]
fn renderer_pipeline_bakes_shared_post_effects_without_the_3d_package() {
    // The liberation guard: the shared post effects are implemented by the
    // dimension-neutral acacia-post package, so a 2D-only build enabling it may
    // bake bloom, tone mapping, anti-aliasing and the composite without ever
    // enabling acacia-rendering3d.
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-post\"",
        &[
            TONEMAP_FEATURE_ID,
            BLOOM_FEATURE_ID,
            ANTI_ALIASING_FEATURE_ID,
            SPRITES_FEATURE_ID,
            COMPOSITE_FEATURE_ID,
        ],
        &test_target(),
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    assert!(
        !ctx.engine_packages.contains("acacia-rendering3d"),
        "the fixture must stay 2D-only: {:?}",
        ctx.engine_packages.enabled()
    );
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest.renderers.defaults == [RENDERER_ASSET_ID.parse::<AssetId>().unwrap()],
        "a 2D build with acacia-post should bake the shared post effects"
    );
}

#[cfg(feature = "acacia-ui")]
#[test]
fn renderer_pipeline_bakes_without_scripting_package() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\"",
        &[SPRITES_FEATURE_ID, UI_OVERLAY_FEATURE_ID],
        &test_target(),
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest.renderers.defaults == [RENDERER_ASSET_ID.parse::<AssetId>().unwrap()],
        "a Rust-script-player shape (render packages, no acacia-script-cs) should bake a renderer payload"
    );
}

#[cfg(feature = "acacia-ui")]
#[test]
fn renderer_pipeline_requires_the_exact_import_target() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let web_target = acacia_asset::ImportTarget::standard("web", ImportRole::Client).unwrap();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\"",
        &[SPRITES_FEATURE_ID, UI_OVERLAY_FEATURE_ID],
        &web_target,
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let error = step_write_runtime_manifest(&ctx).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::ProjectRenderer(ref inner)
                if matches!(
                    inner.as_ref(),
                    acacia_render::config::ProjectRendererCompileError::MissingTargetManifest { target }
                        if *target == test_target().cache_key()
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[cfg(feature = "scripting")]
#[test]
fn renderer_pipeline_absent_bakes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("renderer-less.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering2d", "acacia-script-cs"]
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        manifest.renderers,
        acacia_loader::RendererManifest::default(),
        "a project that authors no renderer must bake no payload"
    );
}

/// Author the 2D renderer project, then register a second 2D renderer and a 3D
/// renderer beside it, with the 3D one as the Camera3D default.
fn write_two_family_renderer_project(project_dir: &std::path::Path, packages: &str) {
    let target = test_target();
    write_2d_renderer_project(project_dir, packages, &[SPRITES_FEATURE_ID], &target);
    let mut assets = renderer_project_assets();
    assets.push((
        SECOND_RENDERER_2D_ID,
        "rendering/second_renderer.acaciadata",
        "acacia.render.renderer2d",
    ));
    assets.push((
        RENDERER_3D_ID,
        "rendering/renderer_3d.acaciadata",
        "acacia.render.renderer3d",
    ));
    write_renderer_registry(project_dir, &assets, &target);
    write_settings_file(
        project_dir,
        "assets/rendering/second_renderer.acaciadata",
        "type = \"acacia.render.renderer2d\"\nisometric_angle = 30.0\nfeature_assets = []\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/renderer_3d.acaciadata",
        "type = \"acacia.render.renderer3d\"\nfeature_assets = []\n",
    );
    write_settings_file(
        project_dir,
        "settings/project/render_pipeline.acaciadata",
        &format!(
            "type = \"acacia.render.renderpipeline\"\ndefault_camera2d_renderer = \"{RENDERER_ASSET_ID}\"\ndefault_camera3d_renderer = \"{RENDERER_3D_ID}\"\n"
        ),
    );
}

fn baked_renderer_ids(manifest: &RuntimeManifest) -> Vec<AssetId> {
    manifest
        .renderers
        .renderers
        .iter()
        .map(|renderer| renderer.id)
        .collect()
}

fn sorted_ids(ids: &[&str]) -> Vec<AssetId> {
    let mut ids = ids
        .iter()
        .map(|id| id.parse::<AssetId>().unwrap())
        .collect::<Vec<_>>();
    ids.sort_by_key(|id| id.value());
    ids
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn renderers_bake_every_registered_renderer_of_each_drawn_camera_kind() {
    // A camera may name any renderer the project registers, from its scene or
    // from a script, so a build that draws both camera kinds bakes them all,
    // keyed by id, and records each kind's default.
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_two_family_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-rendering3d\"",
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        baked_renderer_ids(&manifest),
        sorted_ids(&[RENDERER_ASSET_ID, SECOND_RENDERER_2D_ID, RENDERER_3D_ID])
    );
    let renderer_3d: AssetId = RENDERER_3D_ID.parse().unwrap();
    assert_eq!(
        manifest.renderers.defaults,
        [renderer_3d, RENDERER_ASSET_ID.parse().unwrap()]
    );
    let second = acacia_render::AcaciaRendererConfig::from_binary(
        manifest
            .renderers
            .pipeline(SECOND_RENDERER_2D_ID.parse().unwrap())
            .expect("the second 2D renderer is baked"),
    )
    .unwrap();
    assert_eq!(
        second.settings.get("isometric_angle"),
        Some(&acacia_binary::Value::Float(30.0))
    );
    let config_3d = acacia_render::AcaciaRendererConfig::from_binary(
        manifest.renderers.pipeline(renderer_3d).unwrap(),
    )
    .unwrap();
    assert_eq!(
        config_3d.asset_type.as_deref(),
        Some("acacia.render.renderer3d")
    );
}

#[test]
fn a_2d_only_build_bakes_no_3d_renderer() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_two_family_renderer_project(project_dir, "\"acacia-rendering2d\"");

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert_eq!(
        baked_renderer_ids(&manifest),
        sorted_ids(&[RENDERER_ASSET_ID, SECOND_RENDERER_2D_ID])
    );
    assert_eq!(
        manifest.renderers.defaults,
        [RENDERER_ASSET_ID.parse::<AssetId>().unwrap()]
    );
}

/// Author the two-family project with `levels`, the TOML of its quality
/// levels, after its defaults.
fn write_quality_level_project(project_dir: &std::path::Path, levels: &str) {
    write_two_family_renderer_project(project_dir, "\"acacia-rendering2d\"");
    write_settings_file(
        project_dir,
        "settings/project/render_pipeline.acaciadata",
        &format!(
            "type = \"acacia.render.renderpipeline\"\n\
             default_camera2d_renderer = \"{RENDERER_ASSET_ID}\"\n\
             default_camera3d_renderer = \"{RENDERER_3D_ID}\"\n{levels}"
        ),
    );
}

fn quality_level_build(project_dir: &std::path::Path) -> Result<(), String> {
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_write_runtime_manifest(&ctx).map_err(|error| error.to_string())?;
    let manifest = decode_runtime_manifest(&ctx);
    let level_ids = |level: &acacia_loader::BakedQualityLevel| (level.defaults.clone(), level.substitutions.clone());
    let levels: Vec<_> = manifest.renderers.quality_levels.iter().map(level_ids).collect();
    let renderer_2d: AssetId = RENDERER_ASSET_ID.parse().unwrap();
    let second_2d: AssetId = SECOND_RENDERER_2D_ID.parse().unwrap();
    assert_eq!(
        levels,
        [
            (vec![second_2d], Vec::new()),
            (Vec::new(), vec![(renderer_2d, second_2d)]),
        ],
        "a 2D build bakes what each level selects of the 2D renderers, and nothing of the 3D ones"
    );
    assert_eq!(
        baked_renderer_ids(&manifest),
        sorted_ids(&[RENDERER_ASSET_ID, SECOND_RENDERER_2D_ID])
    );
    Ok(())
}

#[test]
fn quality_levels_bake_the_renderers_they_select_of_each_drawn_kind() {
    let dir = tempfile::tempdir().unwrap();
    write_quality_level_project(
        dir.path(),
        &format!(
            "\n[[quality_levels]]\n\
             default_camera2d_renderer = \"{SECOND_RENDERER_2D_ID}\"\n\
             default_camera3d_renderer = \"{RENDERER_3D_ID}\"\n\
             sample_count = 1\n\n\
             [[quality_levels]]\n\
             render_scale = 0.5\n\
             [quality_levels.renderer_substitutions]\n\
             \"{RENDERER_ASSET_ID}\" = \"{SECOND_RENDERER_2D_ID}\"\n\
             \"{RENDERER_3D_ID}\" = \"{RENDERER_3D_ID}\"\n"
        ),
    );

    quality_level_build(dir.path()).unwrap();
}

#[test]
fn a_quality_level_substitute_must_be_a_registered_renderer_of_the_same_kind() {
    for (substitute, expected) in [
        (RENDERER_3D_ID, "another camera kind"),
        (
            "9d0c5a7e-2b41-4f8e-a6d3-c17b0e5f9a24",
            "is not registered in the project import registry",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        write_quality_level_project(
            dir.path(),
            &format!(
                "\n[[quality_levels]]\n\
                 [quality_levels.renderer_substitutions]\n\
                 \"{RENDERER_ASSET_ID}\" = \"{substitute}\"\n"
            ),
        );

        let error = quality_level_build(dir.path()).expect_err("the substitute is rejected");

        assert!(error.contains(expected), "{substitute}: {error}");
    }
}

#[test]
fn webgpu_capability_warnings_land_in_build_report_warnings() {
    struct WebGpuUnsupportedFeature {
        id: &'static str,
        required_by: acacia_render::RenderingPaths,
    }

    impl acacia_render::AcaciaRenderFeature for WebGpuUnsupportedFeature {
        fn id(&self) -> &'static str {
            self.id
        }

        fn name(&self) -> &str {
            self.id
        }

        fn add_passes(
            &self,
            _graph: &mut acacia_render::RenderGraph,
            _ctx: &acacia_render::RenderGraphContext<'_>,
        ) {}
    }

    impl acacia_render::engine::NativeRenderFeature for WebGpuUnsupportedFeature {

        fn required_by(&self) -> acacia_render::RenderingPaths {
            self.required_by
        }

        fn supported_on(&self, capabilities: &acacia_rhi::GraphicsCapabilities) -> bool {
            capabilities.features.contains(acacia_rhi::GraphicsFeatures::SHADER_F16)
        }
}

    const F16_FEATURE_ID: &str = "7f8b1c44-9e2a-4d61-b503-82c4e1f7a309";
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let target = test_target();
    write_2d_renderer_project(project_dir, "\"acacia-rendering2d\"", &[SPRITES_FEATURE_ID], &target);
    let mut assets = renderer_project_assets();
    assets.push((
        F16_FEATURE_ID,
        "rendering/feature_f16.acaciadata",
        "TestF16FeatureAsset",
    ));
    write_renderer_registry(project_dir, &assets, &target);
    write_settings_file(
        project_dir,
        "assets/rendering/feature_f16.acaciadata",
        "type = \"TestF16FeatureAsset\"\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/default_renderer.acaciadata",
        &format!(
            "type = \"acacia.render.renderer2d\"\nfeature_assets = [\"{SPRITES_FEATURE_ID}\", \"{F16_FEATURE_ID}\"]\n"
        ),
    );

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let mut registry = runtime_manifest::render_features(&ctx);
    registry.register(
        acacia_render::config::RenderFeatureDescriptor::new("test::f16_effect", "TestF16FeatureAsset")
            .with_kinds(&[acacia_render::CameraSourceKind::Camera2D]),
        |_kind| {
            Ok(Box::new(WebGpuUnsupportedFeature {
                id: "test::f16_effect",
                required_by: acacia_render::RenderingPaths::NONE,
            }))
        },
    );

    let (_renderers, renderer_warnings) =
        runtime_manifest::step_write_runtime_manifest_with_registry(&ctx, &registry).unwrap();
    let expected = format!(
        "{}: render feature \"test::f16_effect\" needs what this graphics device lacks; \
         the renderer draws without it",
        TargetPlatform::Linux.as_str()
    );
    assert_eq!(renderer_warnings, [expected.as_str()]);

    let (succeeded_report, outcome) = build_report_from_execution(
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        std::time::Duration::from_millis(5),
        BuildExecution {
            paths: Ok(ctx.paths.clone()),
            stages: Vec::new(),
            bundle_size: None,
            warnings: renderer_warnings.clone(),
        },
    );
    assert!(outcome.is_ok());
    assert_eq!(succeeded_report.warnings, [expected.as_str()]);
    let json = serde_json::to_value(&succeeded_report).unwrap();
    let decoded: acacia_editor_protocol::build::BuildReport = serde_json::from_value(json).unwrap();
    assert_eq!(decoded.warnings, [expected.as_str()]);

    let (failed_report, outcome) = build_report_from_execution(
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        std::time::Duration::from_millis(5),
        BuildExecution {
            paths: Err(crate::error::HostBuildError::SoftwareAdapterAllowNotPermitted.into()),
            stages: Vec::new(),
            bundle_size: None,
            warnings: renderer_warnings,
        },
    );
    assert!(outcome.is_err());
    assert_eq!(failed_report.warnings, [expected.as_str()]);
}
