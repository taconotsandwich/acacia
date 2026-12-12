use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_app::App;
use acacia_core::AssetState;
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetLoaderPlugin, AssetServer, DevelopmentCatalog, MemoryProvider};
use acacia_node::{NodeComponentRegistry, NodePlugin};
use acacia_ui_text::Font;

#[test]
fn a_standalone_text_scene_settles_its_font_registry_before_activation() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(crate::UiPlugin);
    let font = AssetId::new();
    let unrelated = AssetId::new();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(
        font,
        Font::TYPE_NAME,
        "fonts.bin",
        Some("project://assets/fonts/mono.ttf"),
    );
    catalog.register(
        unrelated,
        "acacia.loader.bytes",
        "unrelated.bin",
        Some("project://assets/unrelated.bin"),
    );
    let mut provider = MemoryProvider::new();
    provider.insert(
        font,
        include_bytes!("../../../../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf").to_vec(),
    );
    let server = app.world.resource_mut::<AssetServer>();
    server.add_catalog(catalog);
    server.add_provider(provider);
    let scene = acacia_node::parse_node_file(&format!(
        r#"[node_file]
id = "{}"
name = "World text"
format_version = {NODE_FORMAT}
[[node]]
id = "{}"
name = "Text"
dimension = "general"
[node.components.TextRenderer]
Text = "Ready"
"#,
        AssetId::new(),
        AssetId::new()
    ))
    .unwrap();
    let (scene, issues) =
        acacia_node::canonicalize_node_components(&scene, &app.world.resource::<NodeComponentRegistry>());
    assert!(issues.is_empty(), "{issues:?}");
    acacia_node::load_node_file_into_world(&mut app.world, &scene).unwrap();
    let server = app.world.resource::<AssetServer>();
    assert_eq!(
        server.get_handle::<Font>(font).map(|handle| handle.state()),
        Some(AssetState::Loaded)
    );
    assert!(server.get_untyped_handle(unrelated).is_none());
}
