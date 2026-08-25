// Renderer-pipeline bake validation: which authored render features a build may
// bake, and the packages it must enable to honor them at runtime. Included into
// the same `build::tests` module as `runtime_manifest_tests.rs`, so it reuses
// that fragment's `write_settings_file` / `decode_runtime_manifest` helpers.

const RENDERER_ASSET_ID: &str = "1b90585d-16a8-4d97-b2a2-816aa7b422bc";
const RENDER2D_FEATURE_ID: &str = "a0a4fa2d-fd81-4db4-9feb-d4f8c8fce7c6";
const UI_OVERLAY_FEATURE_ID: &str = "d78501c8-6036-4ff5-9aba-40461c15663b";
const COMPOSITE_FEATURE_ID: &str = "83e9e13d-6e88-48ab-b164-c6d928ff0dc9";
const TONEMAP_FEATURE_ID: &str = "5c0a4a58-1f0e-4f6c-9d3a-2b7c1e4f8a91";
const BLOOM_FEATURE_ID: &str = "0f2d6b34-77c5-4c0e-8a1b-9d5e3f6a2c40";
const ANTI_ALIASING_FEATURE_ID: &str = "e41b8f92-3a6d-4c57-b0e8-71c2d9a45f6b";

/// Author a Camera2D renderer project: an `acacia.toml` enabling `packages`, an
/// asset registry mapping every feature id, the feature `.acaciadata` files
/// (render2d, ui_overlay, composite, tonemap, bloom, anti_aliasing), and a
/// renderer that references the given `feature_ids`, selected as the project's
/// default 2D renderer.
fn write_2d_renderer_project(
    project_dir: &std::path::Path,
    packages: &str,
    feature_ids: &[&str],
    target: &acacia_asset::ImportTarget,
) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "renderer-test"
[engine]
version = "0.1.0"

[engine.packages]
enabled = [{packages}]
"#
        ),
    )
    .unwrap();

    let asset_entry = |id: &str, path: &str, type_name: &str| {
        format!(
            "\n[[assets]]\nid = \"{id}\"\npath = \"assets/{path}\"\nkey = \"project://assets/{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
        )
    };
    let registry = format!(
        "schema = 2\n{}{}{}{}{}{}{}",
        asset_entry(
            RENDERER_ASSET_ID,
            "rendering/default_renderer.acaciadata",
            "AcaciaRendererAsset2D"
        ),
        asset_entry(
            RENDER2D_FEATURE_ID,
            "rendering/feature_render2d.acaciadata",
            "AcaciaRenderFeature2D"
        ),
        asset_entry(
            UI_OVERLAY_FEATURE_ID,
            "rendering/feature_ui_overlay.acaciadata",
            "AcaciaUiOverlayFeature"
        ),
        asset_entry(
            COMPOSITE_FEATURE_ID,
            "rendering/feature_composite.acaciadata",
            "AcaciaCompositeFeature"
        ),
        asset_entry(
            TONEMAP_FEATURE_ID,
            "rendering/feature_tonemap.acaciadata",
            "AcaciaTonemapFeature"
        ),
        asset_entry(
            BLOOM_FEATURE_ID,
            "rendering/feature_bloom.acaciadata",
            "AcaciaBloomFeature"
        ),
        asset_entry(
            ANTI_ALIASING_FEATURE_ID,
            "rendering/feature_anti_aliasing.acaciadata",
            "AcaciaAntiAliasingFeature"
        ),
    );
    let registry = acacia_asset::AssetRegistry::from_toml(&registry).unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_dir).unwrap();
    *write.registry_mut() = registry;
    write.manifest_mut(target);
    write.commit().unwrap();

    write_settings_file(
        project_dir,
        "assets/rendering/feature_render2d.acaciadata",
        "type = \"AcaciaRenderFeature2D\"\norder = 10\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_composite.acaciadata",
        "type = \"AcaciaCompositeFeature\"\norder = 20\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_ui_overlay.acaciadata",
        "type = \"AcaciaUiOverlayFeature\"\norder = 30\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_tonemap.acaciadata",
        "type = \"AcaciaTonemapFeature\"\norder = 5\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_bloom.acaciadata",
        "type = \"AcaciaBloomFeature\"\norder = 6\n",
    );
    write_settings_file(
        project_dir,
        "assets/rendering/feature_anti_aliasing.acaciadata",
        "type = \"AcaciaAntiAliasingFeature\"\norder = 7\n",
    );

    let refs = feature_ids
        .iter()
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(", ");
    write_settings_file(
        project_dir,
        "assets/rendering/default_renderer.acaciadata",
        &format!("type = \"AcaciaRendererAsset2D\"\nfeature_assets = [{refs}]\n"),
    );

    write_settings_file(
        project_dir,
        "settings/project/render_pipeline.acaciadata",
        &format!(
            "type = \"AcaciaRenderPipelineAsset\"\ndefault_camera2d_renderer = \"{RENDERER_ASSET_ID}\"\n"
        ),
    );
}

#[test]
fn renderer_pipeline_bakes_for_2d_build_with_ui_and_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\", \"acacia-script-cs\"",
        &[RENDER2D_FEATURE_ID, UI_OVERLAY_FEATURE_ID],
        &test_target(),
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest.renderer_pipeline.is_some(),
        "a 2D build authoring only render2d + ui_overlay should bake a renderer payload"
    );
}

#[test]
fn renderer_pipeline_rejects_feature_whose_package_is_absent() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\", \"acacia-script-cs\"",
        &[
            RENDER2D_FEATURE_ID,
            UI_OVERLAY_FEATURE_ID,
            COMPOSITE_FEATURE_ID,
        ],
        &test_target(),
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let err = step_write_runtime_manifest(&ctx).unwrap_err().to_string();
    assert!(
        err.contains("acacia::composite"),
        "error should name the offending feature: {err}"
    );
    assert!(
        err.contains("acacia-post"),
        "error should name the missing implementing package: {err}"
    );
}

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
            RENDER2D_FEATURE_ID,
            COMPOSITE_FEATURE_ID,
        ],
        &test_target(),
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    assert!(
        !ctx.engine_packages.contains("acacia-rendering3d"),
        "the fixture must stay 2D-only: {:?}",
        ctx.engine_packages.enabled()
    );
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest.renderer_pipeline.is_some(),
        "a 2D build with acacia-post should bake the shared post effects"
    );
}

#[test]
fn renderer_pipeline_bakes_without_scripting_package() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\"",
        &[RENDER2D_FEATURE_ID, UI_OVERLAY_FEATURE_ID],
        &test_target(),
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest.renderer_pipeline.is_some(),
        "a Rust-script-player shape (render packages, no acacia-script-cs) should bake a renderer payload"
    );
}

#[test]
fn renderer_pipeline_requires_the_exact_import_target() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let web_target = acacia_asset::ImportTarget::standard("web", ImportRole::Client).unwrap();
    write_2d_renderer_project(
        project_dir,
        "\"acacia-rendering2d\", \"acacia-ui\"",
        &[RENDER2D_FEATURE_ID, UI_OVERLAY_FEATURE_ID],
        &web_target,
    );

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    let error = step_write_runtime_manifest(&ctx).unwrap_err().to_string();
    assert!(error.contains("has no manifest for target"), "{error}");
    assert!(error.contains(&test_target().cache_key()), "{error}");
}

#[test]
fn renderer_pipeline_absent_bakes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "renderer-less"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering2d", "acacia-script-cs"]
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    step_write_runtime_manifest(&ctx).unwrap();

    let manifest = decode_runtime_manifest(&ctx);
    assert!(
        manifest.renderer_pipeline.is_none(),
        "a project that authors no renderer must bake no payload"
    );
}
