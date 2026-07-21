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
        project_dir.join("acacia.toml"),
        format!(
            r#"
[project]
name = "graph-view-pack-boundary"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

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
        r#"<html><head><link rel="stylesheet" href="assigned.css"></head><body></body></html>"#;
    let default_markup =
        r#"<html><head><link rel="stylesheet" href="default.css"></head><body></body></html>"#;
    std::fs::write(graph_ui.join("assigned.html"), assigned_markup).unwrap();
    std::fs::write(graph_ui.join("assigned.css"), ".node { color: red; }").unwrap();
    std::fs::write(graph_ui.join("default.html"), default_markup).unwrap();
    std::fs::write(graph_ui.join("default.css"), ".node { color: blue; }").unwrap();

    let cache_dir = project_dir.join(".acacia-cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    for (id, bytes) in [
        (assigned_runtime, b"assigned-runtime".as_slice()),
        (assigned_view, assigned_markup.as_bytes()),
        (assigned_css, b"assigned-editor-css".as_slice()),
        (default_runtime, b"default-runtime".as_slice()),
        (default_view, default_markup.as_bytes()),
        (default_css, b"default-editor-css".as_slice()),
    ] {
        std::fs::write(cache_dir.join(format!("{id}.bin")), bytes).unwrap();
    }
    std::fs::remove_file(graph_ui.join("default.html")).unwrap();

    std::fs::write(
        project_dir.join("assets.registry"),
        format!(
            r#"
schema = 1

[[assets]]
id = "{assigned_runtime}"
path = "assets/textures/assigned.png"
key = "project://assets/textures/assigned.png"
type_name = "Texture"

[[assets]]
id = "{assigned_view}"
path = "assets/ui/graph/assigned.html"
key = "project://assets/ui/graph/assigned.html"
type_name = "UIDocument"
labels = ["graph-view:acacia.test.node.assigned"]

[[assets]]
id = "{assigned_css}"
path = "assets/ui/graph/assigned.css"
key = "project://assets/ui/graph/assigned.css"
type_name = "TextAsset"

[[assets]]
id = "{default_runtime}"
path = "assets/textures/default.png"
key = "project://assets/textures/default.png"
type_name = "Texture"

[[assets]]
id = "{default_view}"
path = "assets/ui/graph/default.html"
key = "project://assets/ui/graph/default.html"
type_name = "UIDocument"
labels = ["graph-view:acacia.test.node.default"]

[[assets]]
id = "{default_css}"
path = "assets/ui/graph/default.css"
key = "project://assets/ui/graph/default.css"
type_name = "TextAsset"
"#,
        ),
    )
    .unwrap();

    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    build_and_pack_content_groups(&ctx).unwrap();
    step_generate_catalog(&ctx).unwrap();

    for group in ["core.group", "default.group"] {
        let bytes = std::fs::read(ctx.build_dir.join("data/groups").join(group)).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    }

    let catalog =
        BinaryCatalog::from_bytes(&std::fs::read(ctx.build_dir.join("data/catalog.bin")).unwrap())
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
