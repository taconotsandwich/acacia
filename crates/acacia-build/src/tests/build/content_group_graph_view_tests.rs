#[test]
fn pack_content_groups_excludes_graph_view_html_and_linked_css() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    let assigned_runtime = AssetId::new();
    let assigned_view = AssetId::new();
    let assigned_css = AssetId::new();
    let default_runtime = AssetId::new();
    let default_view = AssetId::new();
    let default_css = AssetId::new();

    std::fs::write(
        project_dir.join("graph-view-pack-boundary.acaprj"),
        format!(
            r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering"]

[assets.labels]
core = ["{assigned_runtime}", "{assigned_view}", "{assigned_css}"]

[assets.content_groups.core]
labels = ["core"]
compression = "none"
"#,
        ),
    )
    .unwrap();

    let graph_ui = project_dir.join("assets/ui/graph");
    std::fs::create_dir_all(&graph_ui).unwrap();
    let assigned_markup =
        r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="assigned.css"></head><body></body></html>"#;
    let default_markup =
        r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="default.css"></head><body></body></html>"#;
    std::fs::write(graph_ui.join("assigned.html"), assigned_markup).unwrap();
    std::fs::write(graph_ui.join("assigned.css"), ".node { color: red; }").unwrap();
    std::fs::write(graph_ui.join("default.html"), default_markup).unwrap();
    std::fs::write(graph_ui.join("default.css"), ".node { color: blue; }").unwrap();

    let assigned_document = compiled_ui_document(assigned_markup);
    let default_document = compiled_ui_document(default_markup);
    for (id, bytes) in [
        (assigned_runtime, b"assigned-runtime".as_slice()),
        (assigned_view, assigned_document.as_slice()),
        (assigned_css, b"assigned-editor-css".as_slice()),
        (default_runtime, b"default-runtime".as_slice()),
        (default_view, default_document.as_slice()),
        (default_css, b"default-editor-css".as_slice()),
    ] {
        write_import_output(
            project_dir,
            &test_target(),
            id,
            &format!("graph-{id}.artifact"),
            bytes,
        );
    }
    std::fs::remove_file(graph_ui.join("default.html")).unwrap();

    write_project_registry(
        project_dir,
        &format!(
            r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{assigned_runtime}"
path = "assets/textures/assigned.png"
key = "project://assets/textures/assigned.png"
type_name = "acacia.image.texture"

[assets.importer]
importer_id = "image"

[assets.importer.settings]

[[assets]]
id = "{assigned_view}"
path = "assets/ui/graph/assigned.html"
key = "project://assets/ui/graph/assigned.html"
type_name = "acacia.node.nodeasset"
labels = ["graph-view:acacia.test.node.assigned"]

[assets.importer]
importer_id = "ui-document"

[assets.importer.settings]

[[assets]]
id = "{assigned_css}"
path = "assets/ui/graph/assigned.css"
key = "project://assets/ui/graph/assigned.css"
type_name = "acacia.loader.text"

[[assets]]
id = "{default_runtime}"
path = "assets/textures/default.png"
key = "project://assets/textures/default.png"
type_name = "acacia.image.texture"

[assets.importer]
importer_id = "image"

[assets.importer.settings]

[[assets]]
id = "{default_view}"
path = "assets/ui/graph/default.html"
key = "project://assets/ui/graph/default.html"
type_name = "acacia.node.nodeasset"
labels = ["graph-view:acacia.test.node.default"]

[assets.importer]
importer_id = "ui-document"

[assets.importer.settings]

[[assets]]
id = "{default_css}"
path = "assets/ui/graph/default.css"
key = "project://assets/ui/graph/default.css"
type_name = "acacia.loader.text"
"#,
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
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    for group in ["core.group", "default.group"] {
        let bytes = std::fs::read(ctx.paths.product_dir().join("data/groups").join(group)).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    }

    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.paths.product_dir().join("data/catalog.bin")).unwrap())
            .unwrap();
    assert!(catalog.resolve_id(assigned_runtime).is_some());
    assert!(catalog.resolve_id(default_runtime).is_some());
    for editor_only in [assigned_view, assigned_css, default_view, default_css] {
        assert!(
            catalog.resolve_id(editor_only).is_none(),
            "editor-only Graph view asset {editor_only} entered the player catalog"
        );
    }
}

#[test]
fn graph_view_stylesheet_closure_uses_recorded_output_not_source_file() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let view_id = AssetId::new();
    let recorded_css_id = AssetId::new();
    let source_css_id = AssetId::new();
    let source_dir = project_dir.join("assets/ui");
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::write(
        source_dir.join("view.html"),
        source_markup(r#"<link rel="stylesheet" href="source.css">"#),
    )
    .unwrap();
    std::fs::write(source_dir.join("recorded.css"), "recorded").unwrap();
    std::fs::write(source_dir.join("source.css"), "source").unwrap();
    write_import_output(
        project_dir,
        &test_target(),
        view_id,
        "view.generated",
        &compiled_ui_document(&source_markup(
            r#"<link rel="stylesheet" href="recorded.css">"#,
        )),
    );

    let registry = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{view_id}"
path = "assets/ui/view.html"
key = "project://assets/ui/view.html"
type_name = "acacia.node.nodeasset"
labels = ["graph-view:acacia.test"]

[assets.importer]
importer_id = "ui-document"

[assets.importer.settings]

[[assets]]
id = "{recorded_css_id}"
path = "assets/ui/recorded.css"
key = "project://assets/ui/recorded.css"
type_name = "acacia.loader.text"

[[assets]]
id = "{source_css_id}"
path = "assets/ui/source.css"
key = "project://assets/ui/source.css"
type_name = "acacia.loader.text"
"#,
    ))
    .unwrap();
    let output_index = ImportOutputIndex::load(project_dir, &test_target()).unwrap();

    let excluded =
        super::content_group_assets::editor_only_graph_view_asset_ids(&registry, &output_index)
            .unwrap();
    assert!(excluded.contains(&view_id));
    assert!(excluded.contains(&recorded_css_id));
    assert!(!excluded.contains(&source_css_id));
}

#[test]
fn graph_view_source_file_does_not_replace_missing_manifest_output() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let view_id = AssetId::new();
    std::fs::create_dir_all(project_dir.join("assets/ui")).unwrap();
    std::fs::write(
        project_dir.join("assets/ui/view.html"),
        source_markup(r#"<link rel="stylesheet" href="source.css">"#),
    )
    .unwrap();
    let target = test_target();
    ensure_import_target(project_dir, &target);

    let registry = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{view_id}"
path = "assets/ui/view.html"
key = "project://assets/ui/view.html"
type_name = "acacia.node.nodeasset"
labels = ["graph-view:acacia.test"]

[assets.importer]
importer_id = "ui-document"

[assets.importer.settings]
"#,
    ))
    .unwrap();
    let output_index = ImportOutputIndex::load(project_dir, &target).unwrap();

    let error =
        super::content_group_assets::editor_only_graph_view_asset_ids(&registry, &output_index)
            .unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::GraphViewMissingOutput { path, .. }
                        if path == "assets/ui/view.html"
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn graph_view_output_that_is_not_a_compiled_document_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let view_id = AssetId::new();
    std::fs::create_dir_all(project_dir.join("assets/ui")).unwrap();
    write_import_output(
        project_dir,
        &test_target(),
        view_id,
        "view.generated",
        br#"<link rel="stylesheet" href="recorded.css">"#,
    );

    let registry = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{view_id}"
path = "assets/ui/view.html"
key = "project://assets/ui/view.html"
type_name = "acacia.node.nodeasset"
labels = ["graph-view:acacia.test"]

[assets.importer]
importer_id = "ui-document"

[assets.importer.settings]
"#,
    ))
    .unwrap();
    let output_index = ImportOutputIndex::load(project_dir, &test_target()).unwrap();

    let error =
        super::content_group_assets::editor_only_graph_view_asset_ids(&registry, &output_index)
            .unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::InvalidGraphViewDocument { path, .. }
                        if path == "assets/ui/view.html"
                )
        ),
        "unexpected error: {error:?}"
    );
}

/// A whole authored document whose head carries `head`, the shape a project
/// file has.
fn source_markup(head: &str) -> String {
    format!("<!DOCTYPE html><html><head>{head}</head><body></body></html>")
}

/// The bytes an import writes for `markup`. A build reads graph views as the
/// compiled documents the import recorded, so the fixtures record the same.
fn compiled_ui_document(markup: &str) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    let asset = acacia_ui_compiler::compile_ui_document("assets/ui/view.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("fixture markup must compile:\n{errors}"));
    acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&asset))
        .expect("UI NodeAsset encodes")
}

#[test]
fn incompatible_runtime_ui_payload_is_rejected_before_packing() {
    use super::content_group_assets::validate_ui_payload;
    let bytes = compiled_ui_document("<!DOCTYPE html><html><body><button>Save</button></body></html>");
    validate_ui_payload(
        "assets/ui/editor.html",
        "acacia.node.nodeasset",
        &bytes,
    )
    .unwrap();
    let error = validate_ui_payload(
        "assets/ui/editor.html",
        "acacia.node.nodeasset",
        &bytes[..bytes.len() - 1],
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::IncompatibleUIDocument { path, .. }
                        if path == "assets/ui/editor.html"
                )
        ),
        "unexpected error: {error:?}"
    );
    validate_ui_payload("assets/data.bin", "acacia.loader.binary", b"opaque bytes").unwrap();
}
