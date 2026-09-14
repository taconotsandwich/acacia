use super::*;
use acacia_api_desc::ComponentCategory;
use acacia_editor::presentation::hierarchy::flatten_hierarchy;

#[test]
fn ui_canvas_node_appends_ui_document_rows() {
    let temp = tempfile::tempdir().unwrap();
    let document_path = temp.path().join("assets/ui/hud.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
            &document_path,
            "<html>\n  <head><style>#panel-root { width: 320px; }</style></head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\">Title</label>\n      <button data-acacia-id=\"button\" class=\"primary\">Click</button>\n    </panel>\n  </body>\n</html>\n",
        )
        .unwrap();

    let mut canvas = acacia_binary::Table::new();
    canvas.insert(
        "Document".to_string(),
        acacia_binary::Value::String("ui-asset".to_string()),
    );
    let mut host = node("node-1", "Canvas", None, 0);
    host.components
        .insert("UICanvas".to_string(), acacia_binary::Value::Table(canvas));

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_nodes(vec![host]);
    state.set_assets(vec![AssetEntry::new(
        "ui-asset",
        "hud.html",
        "acacia.uicore.compileduidocument",
        "assets/ui/hud.html",
    )]);
    state.select_node("node-1");

    let snapshot = state.snapshot();
    let rows = ui_document_inspector_rows(&snapshot, "ui-asset", "button", false)
        .expect("UICanvas node should resolve its UIDocument asset");

    assert_eq!(rows.selected_asset_id, "ui-asset");
    assert_eq!(rows.selected_element_id, "button");
    assert!(rows.focused_element);
    assert_eq!(rows.rows[0].editor_kind.as_str(), "ui-section-header");
    assert!(
            rows.rows
                .iter()
                .all(|row| row.editor_kind.as_str() != "ui-template-row"),
            "UI template creation belongs on the Asset Structure right-click menu, not Inspector buttons"
        );
    let element_rows = rows
        .rows
        .iter()
        .filter(|row| row.editor_kind.as_str() == "ui-element")
        .collect::<Vec<_>>();
    assert_eq!(element_rows.len(), 3);
    let selected = element_rows
        .iter()
        .find(|row| row.field_key.as_str() == "button")
        .expect("button element row");
    assert!(selected.is_modified);
    assert_eq!(selected.value_x.as_str(), "button");
    assert_eq!(selected.value_y.as_str(), "primary");

    let first_element_field = rows
        .rows
        .iter()
        .position(|row| row.editor_kind.as_str() == "ui-element-field")
        .expect("selected element detail rows");
    let first_outline_row = rows
        .rows
        .iter()
        .position(|row| row.editor_kind.as_str() == "ui-element")
        .expect("document outline rows");
    assert!(
        first_element_field < first_outline_row,
        "selected element fields should be primary when a UI structure row is focused"
    );

    let text_detail = rows
        .rows
        .iter()
        .find(|row| {
            row.editor_kind.as_str() == "ui-element-field"
                && row.component.as_str() == "button"
                && row.field_key.as_str() == "text"
        })
        .expect("selected element text field");
    assert_eq!(text_detail.raw_value.as_str(), "ui-asset");
    assert_eq!(text_detail.value.as_str(), "Click");
}

#[test]
fn ui_document_inspector_appends_linked_stylesheet_rows() {
    let temp = tempfile::tempdir().unwrap();
    let document_path = temp.path().join("assets/ui/hud.html");
    let css_path = temp.path().join("assets/ui/theme.css");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
            &document_path,
            "<html>\n  <head><link rel=\"stylesheet\" href=\"theme.css\" /></head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\"></panel>\n  </body>\n</html>\n",
        )
        .unwrap();
    std::fs::write(&css_path, ".root {\n  color: white;\n  width: 320px;\n}\n").unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "ui-asset",
        "hud.html",
        "acacia.uicore.compileduidocument",
        "assets/ui/hud.html",
    )]);
    state.select_asset("ui-asset");

    let snapshot = state.snapshot();
    let rows = ui_document_inspector_rows(&snapshot, "", "", false)
        .expect("selected UIDocument asset should expose UI document rows");
    assert!(!rows.focused_element);

    let selector = rows
        .rows
        .iter()
        .find(|row| row.field_key.as_str() == "selector:0")
        .expect("stylesheet selector row");
    assert_eq!(selector.editor_kind.as_str(), "ui-stylesheet-field");
    assert_eq!(selector.raw_value.as_str(), "ui-asset");
    assert_eq!(selector.component.as_str(), "theme.css");
    assert_eq!(selector.value.as_str(), ".root");

    let style_sections = rows
        .rows
        .iter()
        .filter(|row| row.editor_kind.as_str() == "ui-style-section")
        .map(|row| row.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        style_sections,
        vec![
            "Layout",
            "Visual",
            "Typography",
            "Interaction",
            "Content",
            "Motion",
            "CSS Source"
        ]
    );

    let width = rows
        .rows
        .iter()
        .find(|row| {
            row.editor_kind.as_str() == "ui-style-text"
                && row.component.as_str() == "panel-root"
                && row.field_key.as_str() == "width"
        })
        .expect("resolved authored CSS width row");
    assert_eq!(width.raw_value.as_str(), "ui-asset");
    assert_eq!(width.value.as_str(), "320px");
    assert_eq!(width.value_y.as_str(), "theme.css .root");

    let visual_color = rows
        .rows
        .iter()
        .find(|row| {
            row.editor_kind.as_str() == "ui-style-color"
                && row.component.as_str() == "panel-root"
                && row.field_key.as_str() == "color"
        })
        .expect("resolved authored CSS color row");
    assert_eq!(visual_color.value.as_str(), "white");
    assert!(visual_color.editable);

    let display = rows
        .rows
        .iter()
        .find(|row| {
            row.editor_kind.as_str() == "ui-style-enum"
                && row.component.as_str() == "panel-root"
                && row.field_key.as_str() == "display"
        })
        .expect("new display property row");
    assert_eq!(display.selected_index, -1);
    assert!(display.editable);

    let stylesheet_color = rows
        .rows
        .iter()
        .find(|row| row.field_key.as_str() == "decl:0:0")
        .expect("stylesheet declaration row");
    assert_eq!(stylesheet_color.editor_kind.as_str(), "ui-stylesheet-field");
    assert_eq!(stylesheet_color.name.as_str(), "color");
    assert_eq!(stylesheet_color.value.as_str(), "white");
}

#[test]
fn css_asset_structure_and_inspector_rows_edit_stylesheet_fields() {
    let temp = tempfile::tempdir().unwrap();
    let css_path = temp.path().join("assets/ui/theme.css");
    std::fs::create_dir_all(css_path.parent().unwrap()).unwrap();
    std::fs::write(&css_path, ".root {\n  color: white;\n  width: 320px;\n}\n").unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "css-asset",
        "theme.css",
        "acacia.uicore.cascadingstylesheets",
        "assets/ui/theme.css",
    )]);
    state.select_asset("css-asset");

    let snapshot = state.snapshot();
    let asset = selected_asset(&snapshot).expect("selected CSS asset");
    let (_source_file, css) = read_css_asset_source(&snapshot.project_path, asset).unwrap();
    let rules = acacia_editor::ui_document::stylesheet_rules(&css);
    let rows = flatten_css_structure(&rules, "decl:0:0", &HashSet::new(), "");

    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].id.as_str(), "selector:0");
    assert_eq!(rows[0].name.as_str(), ".root");
    assert_eq!(rows[1].id.as_str(), "decl:0:0");
    assert!(rows[1].selected);

    let selector_rows = css_asset_inspector_rows(&snapshot, "selector:0")
        .expect("selected CSS asset should expose stylesheet rows");
    let selector = selector_rows
        .iter()
        .find(|row| row.field_key.as_str() == "selector:0")
        .expect("selector edit row");
    assert_eq!(selector.editor_kind.as_str(), "css-stylesheet-field");
    assert_eq!(selector.raw_value.as_str(), "css-asset");
    assert_eq!(selector.value.as_str(), ".root");

    let declaration_rows = css_asset_inspector_rows(&snapshot, "decl:0:0")
        .expect("selected CSS declaration should expose stylesheet rows");
    let color = declaration_rows
        .iter()
        .find(|row| row.field_key.as_str() == "decl:0:0")
        .expect("declaration edit row");
    assert_eq!(color.editor_kind.as_str(), "css-stylesheet-field");
    assert_eq!(color.name.as_str(), "color");
    assert_eq!(color.raw_value.as_str(), "css-asset");
    assert_eq!(color.value.as_str(), "white");
}

#[test]
fn css_asset_selection_yields_source_text_preview() {
    let temp = tempfile::tempdir().unwrap();
    let css_path = temp.path().join("assets/ui/theme.css");
    std::fs::create_dir_all(css_path.parent().unwrap()).unwrap();
    let source = ".root {\n  color: white;\n  width: 320px;\n}\n";
    std::fs::write(&css_path, source).unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "css-asset",
        "theme.css",
        "acacia.uicore.cascadingstylesheets",
        "assets/ui/theme.css",
    )]);
    state.select_asset("css-asset");

    let snapshot = state.snapshot();
    let asset = selected_asset(&snapshot).expect("selected CSS asset");

    // A `.css` selection produces a preview context with `has_preview` true and
    // the file's text populated verbatim.
    assert!(
        asset_has_preview(asset),
        "a selected CSS asset must yield a preview"
    );
    let preview = css_source_preview(&snapshot, asset).expect("CSS asset has a source preview");
    assert_eq!(preview, source);
}

#[test]
fn non_css_assets_keep_their_preview_kind() {
    // An image asset keeps its image preview and produces no CSS source text.
    let image = AssetEntry::new("tex", "hero.png", "acacia.image.texture", "art/hero.png");
    assert!(
        asset_has_preview(&image),
        "an image asset keeps its existing image preview"
    );

    // A kindless, previewless asset stays previewless; neither gains a source
    // text preview from the CSS path.
    let other = AssetEntry::new("readme", "readme.txt", "", "notes/readme.txt");
    assert!(
        !asset_has_preview(&other),
        "a kindless asset with no preview stays previewless"
    );

    // `css_source_preview` never invents text for a non-CSS asset (no file read
    // needed: the kind/extension gate rejects both up front).
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![image.clone(), other.clone()]);
    let snapshot = state.snapshot();
    assert!(css_source_preview(&snapshot, &image).is_none());
    assert!(css_source_preview(&snapshot, &other).is_none());
}

#[test]
fn ui_document_missing_authoring_ids_is_explicit_prepare_guidance() {
    let row = ui_document_error_row("UI element <div> is missing required data-acacia-id");

    assert_eq!(row.editor_kind.as_str(), "none");
    assert_eq!(row.name.as_str(), "Authoring IDs required");
    assert!(row.value.as_str().contains("data-acacia-id"));

    let asset = AssetEntry::new(
        "ui-asset",
        "hud.html",
        "acacia.uicore.compileduidocument",
        "assets/ui/hud.html",
    );
    let action = ui_document_prepare_authoring_row(&asset);
    assert_eq!(action.editor_kind.as_str(), "ui-authoring-action-row");
    assert_eq!(action.raw_value.as_str(), "ui-asset");
    assert_eq!(action.value.as_str(), "Add Authoring IDs");
}

#[test]
fn ui_document_asset_without_authoring_ids_shows_guidance_rows() {
    let temp = tempfile::tempdir().unwrap();
    let document_path = temp.path().join("assets/ui/hud.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
        &document_path,
        "<html><body><div id=\"hud\"><button>Play</button></div></body></html>\n",
    )
    .unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "ui-asset",
        "hud.html",
        "acacia.uicore.compileduidocument",
        "assets/ui/hud.html",
    )]);
    state.select_asset("ui-asset");

    let snapshot = state.snapshot();
    let rows = ui_document_inspector_rows(&snapshot, "", "", false)
        .expect("selected UIDocument asset should expose UI document rows");

    assert_eq!(rows.selected_asset_id, "ui-asset");
    let guidance = rows
        .rows
        .iter()
        .find(|row| row.name.as_str() == "Authoring IDs required")
        .expect("runtime-only HTML should show authoring guidance");
    assert_eq!(guidance.editor_kind.as_str(), "none");
    assert!(guidance.value.as_str().contains("data-acacia-id"));
    let prepare = rows
        .rows
        .iter()
        .find(|row| row.editor_kind.as_str() == "ui-authoring-action-row")
        .expect("runtime-only HTML should expose an explicit prepare action");
    assert_eq!(prepare.raw_value.as_str(), "ui-asset");
    assert_eq!(prepare.value.as_str(), "Add Authoring IDs");
}

#[test]
fn asset_structure_uses_selected_html_asset_without_inspector_target() {
    let temp = tempfile::tempdir().unwrap();
    let document_path = temp.path().join("assets/ui/menu.htm");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
            &document_path,
            "<html><body><panel data-acacia-id=\"menu\"><button data-acacia-id=\"play\">Play</button></panel></body></html>\n",
        )
        .unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "ui-asset",
        "menu.htm",
        "Document",
        "ui/menu.htm",
    )]);
    state.select_asset("ui-asset");

    let mut snapshot = state.snapshot();
    snapshot.inspector_target_type.clear();
    snapshot.inspector_target_id.clear();

    let asset = ui_document_target_asset(&snapshot)
        .expect("Asset Structure should use the selected HTML asset");
    assert_eq!(asset.id, "ui-asset");

    let outline = read_ui_document_outline(&snapshot.project_path, asset)
        .expect("selected HTML asset should expose Asset Structure rows");
    assert_eq!(outline.len(), 2);
    assert_eq!(outline[0].id, "menu");
    assert_eq!(outline[1].id, "play");
}

#[test]
fn asset_structure_reads_selected_node_asset_source() {
    let temp = tempfile::tempdir().unwrap();
    let asset_path = temp.path().join("assets/node-assets/card.acacia");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        r#"[node_file]
id = "11111111-1111-4111-8111-111111111111"
name = "Card"
format_version = 1

[[node]]
id = "22222222-2222-4222-8222-222222222222"
name = "Card"
order = 0
dimension = "general"

[[node]]
id = "33333333-3333-4333-8333-333333333333"
name = "Title"
order = 0
parent = "22222222-2222-4222-8222-222222222222"
dimension = "general"
"#,
    )
    .unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let asset = AssetEntry::new(
        "node-asset",
        "card.acacia",
        "acacia.node.nodeasset",
        "assets/node-assets/card.acacia",
    );
    state.set_assets(vec![asset.clone()]);
    state.select_asset("node-asset");

    let snapshot = state.snapshot();
    let nodes =
        read_node_asset_nodes(&snapshot.project_path, &asset).expect("read node asset nodes");
    let selected = selected_node_asset_row(&nodes, "", "node-asset", "");
    let selected_ids = HashSet::new();
    let rows = flatten_hierarchy(
        &nodes,
        selected.as_str(),
        &HashSet::new(),
        &selected_ids,
        "",
        &HashMap::new(),
    );

    assert_eq!(rows.len(), 2);
    assert!(selected.is_empty());
    assert_eq!(rows[0].name.as_str(), "Card");
    assert!(!rows[0].selected);
    assert_eq!(rows[1].name.as_str(), "Title");
    assert_eq!(rows[1].depth, 1);
}

#[test]
fn asset_structure_inspector_rows_author_node_asset_fields() {
    let temp = tempfile::tempdir().unwrap();
    let asset_path = temp.path().join("assets/node-assets/card.acacia");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        r#"[node_file]
id = "11111111-1111-4111-8111-111111111111"
name = "Card"
format_version = 1

[[node]]
id = "22222222-2222-4222-8222-222222222222"
name = "Card"
order = 7
dimension = "general"

[node.components.Health]
Value = 42.0

[node.scripts."Game.CardLogic"]
Power = 9
"#,
    )
    .unwrap();

    let mut state = acacia_editor::state::EditorState::default();
    let mut descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "Value",
        "Value",
        acacia_api_desc::FieldType::F32,
    ));
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "node-asset",
        "card.acacia",
        "acacia.node.nodeasset",
        "assets/node-assets/card.acacia",
    )]);
    state.select_asset("node-asset");

    let snapshot = state.snapshot();
    let rows = node_asset_inspector_rows(&snapshot, "22222222-2222-4222-8222-222222222222")
        .expect("selected Node asset should expose Asset Structure rows");
    let name = rows
        .iter()
        .find(|row| row.name.as_str() == "Local Node")
        .expect("name row");
    assert_eq!(name.editor_kind.as_str(), "node-asset-text");
    assert!(name.editable);
    assert_eq!(name.raw_value.as_str(), "node-asset");
    assert_eq!(
        name.component.as_str(),
        "22222222-2222-4222-8222-222222222222"
    );
    assert_eq!(name.field_key.as_str(), "name");

    let active = rows
        .iter()
        .find(|row| row.name.as_str() == "Active")
        .expect("active row");
    assert_eq!(active.editor_kind.as_str(), "node-asset-bool");

    let order = rows
        .iter()
        .find(|row| row.name.as_str() == "Order")
        .expect("order row");
    assert_eq!(order.editor_kind.as_str(), "node-asset-int");
    assert_eq!(order.value.as_str(), "7");

    let health_header = rows
        .iter()
        .find(|row| row.editor_kind.as_str() == "section-header" && row.group.as_str() == "Health")
        .expect("Health component section");
    assert_eq!(health_header.component.as_str(), "Health");

    let health_value = rows
        .iter()
        .find(|row| row.group.as_str() == "Health" && row.name.as_str() == "Value")
        .expect("Health.Value row");
    assert_eq!(health_value.value.as_str(), "42.000");
    assert_eq!(health_value.editor_kind.as_str(), "text");
    assert!(!health_value.editable);

    let script_value = rows
        .iter()
        .find(|row| row.group.as_str() == "Game.CardLogic" && row.name.as_str() == "Power")
        .expect("raw script field row");
    assert_eq!(script_value.value.as_str(), "9");
    assert!(!script_value.editable);
}

#[test]
fn asset_structure_collapses_and_filters_html_elements() {
    let source = acacia_editor::ui_document::ui_source(
        "<html><body><panel data-acacia-id=\"panel\"><label data-acacia-id=\"title\">Title</label><button data-acacia-id=\"button\">Play</button></panel></body></html>",
    );
    let outline = acacia_editor::ui_document::outline_rows(&source);
    let collapsed = HashSet::from(["panel".to_string()]);

    let collapsed_rows = flatten_ui_structure(&outline, "panel", &collapsed, "");
    assert_eq!(collapsed_rows.len(), 1);
    assert_eq!(collapsed_rows[0].id.as_str(), "panel");
    assert!(!collapsed_rows[0].expanded);

    let filtered_rows = flatten_ui_structure(&outline, "button", &HashSet::new(), "button");
    assert_eq!(filtered_rows.len(), 1);
    assert_eq!(filtered_rows[0].id.as_str(), "button");
    assert_eq!(filtered_rows[0].depth, 0);
    assert!(filtered_rows[0].selected);
}
