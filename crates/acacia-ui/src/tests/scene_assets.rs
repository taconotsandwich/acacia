use acacia_app::{App, Plugin};
use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_node::{NodeComponentRegistry, NodeFile};
use acacia_ui_core::CompiledUIDocument;

use super::collect;

fn ui_app() -> App {
    let mut app = App::new();
    crate::UIPlugin.build(&mut app);
    app
}

fn empty_scene() -> NodeFile {
    NodeFile {
        header: acacia_node::file::NodeHeader {
            id: Default::default(),
            name: "ui".into(),
            format_version: acacia_node::file::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: Vec::new(),
    }
}

/// What a scene showing `markup` refers to, sorted.
fn references(app: &App, markup: &str) -> Vec<String> {
    let id = AssetId::new();
    let document = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<CompiledUIDocument>(id, &acacia_ui_mount::test_support::compiled_bytes(markup));
    assert!(document.get().is_some());
    let mut references = collect(&app.world, &empty_scene(), &NodeComponentRegistry::new(), &[id]);
    references.sort();
    references
}

#[test]
fn media_attributes_name_assets_and_no_other_attribute_does() {
    let app = ui_app();
    let markup = r##"<!DOCTYPE html><html><body>
        <div id="panel" class="card" data-hint="materials/hint.mat"></div>
        <img src="images/a.png">
        <img src="$image">
        <img src="#local">
    </body></html>"##;
    assert_eq!(references(&app, markup), ["images/a.png"].map(String::from));
}

#[test]
fn style_declarations_name_their_urls_and_material() {
    let app = ui_app();
    let mat_id = AssetId::new();
    let bg_id = AssetId::new();
    let markup = format!(
        r#"<!DOCTYPE html><html><head><style>
        .a {{ -acacia-material: "materials/rule.mat"; }}
        .b {{ -acacia-material: none; }}
        .c {{ background-image: url("images/bg.png"); }}
        .d {{ --icon: wrap(url("images/nested.png")); }}
        .e {{ font-family: "Display Face"; }}
        .g {{ -acacia-material: url("asset:{mat_id}"); background-image: url("asset:{bg_id}"); }}
    </style></head><body>
        <div class="a b c d e g" style="border-image-source: url(images/border.png)"></div>
    </body></html>"#
    );
    let mut expected = vec![
        bg_id.to_string(),
        "images/bg.png".to_owned(),
        "images/border.png".to_owned(),
        "images/nested.png".to_owned(),
        mat_id.to_string(),
        "materials/rule.mat".to_owned(),
    ];
    expected.sort();
    assert_eq!(references(&app, &markup), expected);
}

#[test]
fn stylesheet_font_face_without_base_path_still_collects_nonempty_src() {
    let app = ui_app();
    let sheet_id = AssetId::new();
    let _sheet = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<acacia_ui_core::CascadingStyleSheets>(
            sheet_id,
            br#"@font-face { font-family: "Test"; src: url("fonts/test.ttf"); }"#,
        );
    let refs = collect(&app.world, &empty_scene(), &NodeComponentRegistry::new(), &[sheet_id]);
    assert_eq!(refs, vec!["fonts/test.ttf".to_string()]);
}
