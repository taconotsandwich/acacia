use super::*;
use crate::ReferenceOptionRow;
use acacia_editor::state::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, InspectorField, SectionKind,
};
use slint::Model;

fn node(id: &str, name: &str, parent: Option<&str>, order: i32) -> Node {
    Node::new(id, name)
        .with_parent_id(parent.map(str::to_string))
        .with_order(order)
}

fn node_with_scripts(
    id: &str,
    name: &str,
    parent: Option<&str>,
    order: i32,
    scripts: &[&str],
) -> Node {
    let mut node = node(id, name, parent, order);
    for script in scripts {
        node.scripts.insert(
            (*script).to_string(),
            toml::Value::Table(toml::Table::new()),
        );
    }
    node
}

/// Build an `InspectorOptions` over the given asset/node slices, mirroring
/// what `from_snapshot` produces but without needing a full snapshot.
fn options<'a>(assets: &'a [AssetEntry], nodes: &'a [Node]) -> InspectorOptions<'a> {
    InspectorOptions { assets, nodes }
}

fn ref_field(editor_kind: &str, value: &str) -> InspectorField {
    let mut field = InspectorField::new("TypedSample", "Field", value);
    field.editable = true;
    field.field_key = "field".to_string();
    field.component = "TypedSample".to_string();
    field.editor_kind = editor_kind.to_string();
    field
}

/// An editable "Material" inspector field as editor-core emits them on asset
/// inspection: `group == "Material"`, empty `component`, `editable == true`,
/// and `field_key` equal to the raw TOML key. The empty component is what
/// routes the row's widget to the asset-edit callback for an asset target.
fn material_field(name: &str, key: &str, value: &str, editor_kind: &str) -> InspectorField {
    let mut field = InspectorField::new("Material", name, value);
    field.editable = true;
    field.field_key = key.to_string();
    field.component = String::new();
    field.editor_kind = editor_kind.to_string();
    field
}

/// Flatten a reference-option list into `(label, value)` pairs for assertions.
fn ref_option_pairs(rows: &[ReferenceOptionRow]) -> Vec<(String, String)> {
    rows.iter()
        .map(|row| (row.label.to_string(), row.value.to_string()))
        .collect()
}

/// Flatten a reference-option list into `(label, value, depth, is_folder)`
/// tuples for asserting the tree shape.
fn ref_option_tree(rows: &[ReferenceOptionRow]) -> Vec<(String, String, i32, bool)> {
    rows.iter()
        .map(|row| {
            (
                row.label.to_string(),
                row.value.to_string(),
                row.depth,
                row.is_folder,
            )
        })
        .collect()
}

/// The "fully expanded" collapsed-folder set the picker opens with: empty, so
/// every folder shows its contents.
fn no_collapsed() -> HashSet<String> {
    HashSet::new()
}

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

    let mut canvas = toml::Table::new();
    canvas.insert(
        "Document".to_string(),
        toml::Value::String("ui-asset".to_string()),
    );
    let mut host = node("node-1", "Canvas", None, 0);
    host.components
        .insert("UICanvas".to_string(), toml::Value::Table(canvas));

    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_nodes(vec![host]);
    state.set_assets(vec![AssetEntry::new(
        "ui-asset",
        "hud.html",
        "UIDocument",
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
        "UIDocument",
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
        "CSS",
        "assets/ui/theme.css",
    )]);
    state.select_asset("css-asset");

    let snapshot = state.snapshot();
    let asset = selected_asset(&snapshot).expect("selected CSS asset");
    let (_source_file, css) = read_css_asset_source(&snapshot, asset).unwrap();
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
fn ui_document_missing_authoring_ids_is_explicit_prepare_guidance() {
    let row = ui_document_error_row("UI element <div> is missing required data-acacia-id");

    assert_eq!(row.editor_kind.as_str(), "none");
    assert_eq!(row.name.as_str(), "Authoring IDs required");
    assert!(row.value.as_str().contains("data-acacia-id"));

    let asset = AssetEntry::new("ui-asset", "hud.html", "UIDocument", "assets/ui/hud.html");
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
        "UIDocument",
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

    let outline = read_ui_document_outline(&snapshot, asset)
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
        "Node",
        "assets/node-assets/card.acacia",
    );
    state.set_assets(vec![asset.clone()]);
    state.select_asset("node-asset");

    let snapshot = state.snapshot();
    let nodes = read_node_asset_nodes(&snapshot, &asset).expect("read node asset nodes");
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
    let mut descriptor = ComponentDescriptor::new(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::FieldDescriptor::new(
            "Value",
            "Value",
            acacia_api_desc::FieldType::F32,
        ));
    let mut manifest = acacia_api_desc::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_assets(vec![AssetEntry::new(
        "node-asset",
        "card.acacia",
        "Node",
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
    let root = acacia_editor::ui_document::parse_ui_document(
            "<html><body><panel data-acacia-id=\"panel\"><label data-acacia-id=\"title\">Title</label><button data-acacia-id=\"button\">Play</button></panel></body></html>",
        )
        .unwrap();
    let outline = acacia_editor::ui_document::outline_rows(&root);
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

#[test]
fn component_options_use_native_components_and_compiled_scripts_not_script_assets() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_assets(vec![AssetEntry::new(
        "script-asset",
        "Fake.cs",
        "Script",
        "assets/scripts/Fake.cs",
    )]);
    state.set_script_behavior_manifest(
        vec![ScriptBehaviorEntry {
            full_name: "Game.RealBehavior".to_string(),
            simple_name: "RealBehavior".to_string(),
            type_id: 1,
            callback_mask: 0,
            dimension: acacia_editor::state::ScriptDimension::General,
            fields: Vec::new(),
        }],
        None,
    );
    let mut descriptor = ComponentDescriptor::new(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::FieldDescriptor::new(
            "value",
            "Value",
            acacia_api_desc::FieldType::F32,
        ));
    let mut manifest = acacia_api_desc::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();

    let rows = component_options(&snapshot, "");

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind.as_str(), "Component");
    assert_eq!(rows[0].name.as_str(), "Health");
    assert_eq!(rows[0].value.as_str(), "Health");
    // Category alone, no redundant "Health (game.Health)" DescriptorKey
    // parenthetical (dogfood finding E13).
    assert_eq!(rows[0].path.as_str(), "Core");
    assert_eq!(rows[1].kind.as_str(), "Script");
    assert_eq!(rows[1].name.as_str(), "RealBehavior");
    assert_eq!(rows[1].path.as_str(), "Game.RealBehavior");
    assert_eq!(rows[1].value.as_str(), "Game.RealBehavior");
    assert_eq!(
        component_picker_message(&snapshot),
        "No attachable components"
    );
}

#[test]
fn component_options_use_locked_inspector_target_not_active_selection() {
    let mut active = node("active", "Active", None, 1);
    active
        .components
        .insert("Health".to_string(), toml::Value::Table(toml::Table::new()));
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("locked", "Locked", None, 0), active]);
    state.select_node("locked");
    state.set_inspector_locked(true);
    state.select_node("active");

    let mut descriptor = ComponentDescriptor::new(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::FieldDescriptor::new(
            "value",
            "Value",
            acacia_api_desc::FieldType::F32,
        ));
    let mut manifest = acacia_api_desc::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);

    let snapshot = state.snapshot();
    let rows = component_options(&snapshot, "");

    assert_eq!(snapshot.selected_node_id, "active");
    assert_eq!(snapshot.inspector_target_id, "locked");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name.as_str(), "Health");
}

#[test]
fn component_picker_message_surfaces_manifest_errors_when_no_components_exist() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_script_behavior_manifest(
        Vec::new(),
        Some("compiled script manifest was not found".to_string()),
    );
    let snapshot = state.snapshot();

    assert!(component_options(&snapshot, "").is_empty());
    assert_eq!(
        component_picker_message(&snapshot),
        "compiled script manifest was not found"
    );
    assert!(component_picker_needs_build(&snapshot));
}

/// Regression for dogfood finding E21: native component descriptors
/// (Transform, Camera3D, ...) load unconditionally at project open and are
/// never empty, so a fresh/never-built project still has `component_options`
/// entries from those descriptors. The real script-discovery error must still
/// surface (and drive the Add Component popup's Build Scripts CTA) even
/// though `component_descriptors` is non-empty -- gating on it (the old bug)
/// would hide the error behind the generic "No attachable components"
/// fallback forever.
#[test]
fn component_picker_message_surfaces_manifest_error_even_with_native_components() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_script_behavior_manifest(
        Vec::new(),
        Some(
            "compiled script manifest was not found; run Build Scripts to generate compiled \
             script discovery"
                .to_string(),
        ),
    );
    let mut descriptor = ComponentDescriptor::new(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::FieldDescriptor::new(
            "value",
            "Value",
            acacia_api_desc::FieldType::F32,
        ));
    let mut manifest = acacia_api_desc::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();

    assert!(!snapshot.component_descriptors.is_empty());
    assert_eq!(
        component_picker_message(&snapshot),
        "compiled script manifest was not found; run Build Scripts to generate compiled script \
         discovery"
    );
    assert!(component_picker_needs_build(&snapshot));
}

#[test]
fn component_picker_needs_build_is_false_once_scripts_are_compiled() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_script_behavior_manifest(
        vec![ScriptBehaviorEntry {
            full_name: "Game.RealBehavior".to_string(),
            simple_name: "RealBehavior".to_string(),
            type_id: 1,
            callback_mask: 0,
            dimension: acacia_editor::state::ScriptDimension::General,
            fields: Vec::new(),
        }],
        None,
    );
    let snapshot = state.snapshot();

    assert!(!component_picker_needs_build(&snapshot));
    assert_eq!(
        component_picker_message(&snapshot),
        "No attachable components"
    );
}

/// The Add Component picker for a general node offers only `Any` components
/// and only `general`-dimension scripts — never a `Requires3D` component or an
/// `AcaciaScript3D`, which have no transform to bind on a general node. See
/// `V1 node-dimensionality invariant`.
#[test]
fn component_options_for_general_node_offer_only_any_and_general() {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
        DescriptorKey, DescriptorManifest,
    };
    use acacia_editor::state::{NodeDimension, ScriptDimension};

    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![Node::new_with_dimension(
        "logic",
        "Logic",
        NodeDimension::General,
    )]);
    state.select_node("logic");

    let mk = |key: &str, name: &str, dim: ComponentDimension| {
        ComponentDescriptor::new(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Core,
            ComponentClassification::authoring(),
            dim,
        )
    };
    let mut manifest = DescriptorManifest::new();
    manifest
        .components
        .push(mk("game.AnyThing", "AnyThing", ComponentDimension::Any));
    manifest.components.push(mk(
        "game.ThreeDThing",
        "ThreeDThing",
        ComponentDimension::Requires3D,
    ));
    state.set_component_manifest(manifest);

    let general_script = ScriptBehaviorEntry {
        full_name: "Game.Manager".to_string(),
        simple_name: "Manager".to_string(),
        type_id: 1,
        callback_mask: 0,
        dimension: ScriptDimension::General,
        fields: Vec::new(),
    };
    let script_3d = ScriptBehaviorEntry {
        full_name: "Game.Mover3D".to_string(),
        simple_name: "Mover3D".to_string(),
        type_id: 2,
        callback_mask: 0,
        dimension: ScriptDimension::D3,
        fields: Vec::new(),
    };
    state.set_script_behavior_manifest(vec![general_script, script_3d], None);

    let snapshot = state.snapshot();
    let rows = component_options(&snapshot, "");
    let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();

    assert!(
        names.contains(&"AnyThing"),
        "Any component is offered: {names:?}"
    );
    assert!(
        names.contains(&"Manager"),
        "general script is offered: {names:?}"
    );
    assert!(
        !names.contains(&"ThreeDThing"),
        "a Requires3D component must not be offered on a general node: {names:?}"
    );
    assert!(
        !names.contains(&"Mover3D"),
        "an AcaciaScript3D must not be offered on a general node: {names:?}"
    );
}

#[test]
fn section_header_row_marks_kind_rollup_and_fold() {
    let section = InspectorSection {
        title: "Health".to_string(),
        component: "Health".to_string(),
        fold_key: "Health".to_string(),
        kind: SectionKind::Component,
        fields: Vec::new(),
        is_modified: true,
        is_removable: true,
        enabled: true,
        collapsed: true,
    };
    let row = section_header_row(&section);
    assert_eq!(row.editor_kind.as_str(), "section-header");
    assert_eq!(row.group.as_str(), "Health");
    // field-key carries the fold key the toggle callback reports.
    assert_eq!(row.field_key.as_str(), "Health");
    assert!(row.is_modified);
    assert!(row.collapsed);
    assert!(row.is_removable);
    assert!(!row.script);

    let script_section = InspectorSection {
        title: "PlayerController".to_string(),
        component: "PlayerController".to_string(),
        fold_key: "script:PlayerController".to_string(),
        kind: SectionKind::Script,
        fields: Vec::new(),
        is_modified: false,
        is_removable: true,
        enabled: false,
        collapsed: false,
    };
    let row = section_header_row(&script_section);
    assert!(row.script);
    assert!(!row.enabled);
    assert_eq!(row.group.as_str(), "PlayerController");
}

#[test]
fn inspector_section_rows_omits_internal_node_fields() {
    let mut internal = InspectorField::new("Node", "Id", "node-1");
    internal.field_key = "id".to_string();

    let visible = ref_field("text", "0, 0, 0");
    let section = InspectorSection {
        title: "Transform".to_string(),
        component: String::new(),
        fold_key: "transform".to_string(),
        kind: SectionKind::Transform,
        fields: vec![internal, visible],
        is_modified: false,
        is_removable: false,
        enabled: true,
        collapsed: false,
    };

    let rows = inspector_section_rows(&section, &options(&[], &[]));

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].editor_kind.as_str(), "section-header");
    assert_eq!(rows[1].group.as_str(), "TypedSample");
    assert_eq!(rows[1].name.as_str(), "Field");
}

#[test]
fn material_section_rows_reach_the_bridge_editable_and_unprefixed() {
    // The asset inspector emits an editable "Material" section whose rows
    // carry the raw TOML key in `field_key` and an empty `component`. Every
    // editor kind the material schema produces (color, text, vec2, asset,
    // bool) must survive the sink as an editable row with the field key
    // passed through verbatim and no component prefix, so the shell routes
    // each widget's commit to `set_asset_field` for an asset target.
    let section = InspectorSection {
        title: "Material".to_string(),
        component: String::new(),
        fold_key: "material".to_string(),
        kind: SectionKind::Component,
        fields: vec![
            material_field("Base Color", "base_color", "1, 1, 1, 1", "color"),
            material_field("Metallic", "metallic", "0.5", "text"),
            material_field("Tiling", "tiling", "1, 1", "vec2"),
            material_field("Alpha Mode", "alpha_mode", "Opaque", "text"),
            material_field("Albedo Texture", "albedo_texture", "tex-uuid", "asset"),
            material_field("Double Sided", "double_sided", "false", "bool"),
        ],
        is_modified: false,
        is_removable: false,
        enabled: true,
        collapsed: false,
    };

    let rows = inspector_section_rows(&section, &options(&[], &[]));

    // Section header plus one row per field (base_color folds into a single
    // packed rgba row, so the six fields yield six value rows).
    assert_eq!(rows[0].editor_kind.as_str(), "section-header");
    let value_rows = &rows[1..];
    assert_eq!(value_rows.len(), 6);

    for row in value_rows {
        assert!(
            row.editable,
            "material row {} must reach the UI editable",
            row.field_key
        );
        assert_eq!(
            row.component.as_str(),
            "",
            "material row {} must carry no component so the asset-edit callback fires",
            row.field_key
        );
        assert_eq!(row.group.as_str(), "Material");
        assert!(!row.script);
    }

    // The raw TOML key is forwarded unchanged on every row (no group prefix);
    // the color field's key survives the rgba fold.
    let key_of = |field_key: &str| {
        value_rows
            .iter()
            .find(|row| row.field_key.as_str() == field_key)
            .unwrap_or_else(|| panic!("missing material row for {field_key}"))
    };
    let base_color = key_of("base_color");
    // A standalone color field rewrites to a packed rgba row (all channels
    // share the one key), which the shell dispatches as a single value edit.
    assert_eq!(base_color.editor_kind.as_str(), "rgba");
    assert_eq!(base_color.field_key_x.as_str(), "base_color");
    assert_eq!(base_color.field_key_w.as_str(), "base_color");
    assert_eq!(key_of("metallic").editor_kind.as_str(), "text");
    assert_eq!(key_of("tiling").editor_kind.as_str(), "vec2");
    assert_eq!(key_of("alpha_mode").editor_kind.as_str(), "text");
    assert_eq!(key_of("albedo_texture").editor_kind.as_str(), "asset");
    assert_eq!(key_of("double_sided").editor_kind.as_str(), "bool");
}

#[test]
fn project_settings_rows_reach_the_bridge_editable_with_qualified_keys() {
    // Selecting the project-settings target makes editor-core emit one
    // inspector section per injected category, each row category-qualified in
    // `field_key` (`<category>/<field>`) with an empty `component`. The sink
    // must surface every settings widget kind (vec3, float/text, bool, enum)
    // as an editable row whose qualified key passes through verbatim and whose
    // empty component does not promote it to a node/component edit — so the
    // shell routes each commit to `edit-project-setting` for the
    // project-settings target.
    use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
    use acacia_editor::settings_fields::SettingsCategory;

    let field = |key: &str, label: &str, field_type: SettingsFieldType| SettingsFieldDef {
        key: key.to_string(),
        label: label.to_string(),
        field_type,
        tooltip: None,
        range: None,
        variants: None,
    };
    let enum_field = SettingsFieldDef {
        variants: Some(vec!["Opaque".to_string(), "Blend".to_string()]),
        ..field("alpha_mode", "Alpha Mode", SettingsFieldType::Enum)
    };
    let schema = SettingsSchema {
        sections: vec![SettingsSection {
            title: "Simulation".to_string(),
            fields: vec![
                field("gravity", "Gravity", SettingsFieldType::Vec3),
                field("fixed_timestep", "Fixed Timestep", SettingsFieldType::Float),
                field("ccd_enabled", "CCD Enabled", SettingsFieldType::Bool),
                enum_field,
            ],
        }],
    };

    let mut state = acacia_editor::state::EditorState::default();
    state.set_settings_categories(vec![SettingsCategory::new("physics", "Physics", schema)]);
    state.select_project_settings();
    let snapshot = state.snapshot();
    assert_eq!(snapshot.inspector_target_type, "project-settings");

    let options = InspectorOptions::from_snapshot(&snapshot);
    let rows = snapshot
        .inspector_sections
        .iter()
        .flat_map(|section| inspector_section_rows(section, &options))
        .collect::<Vec<_>>();

    // The section header carries the category label, deliberately not "Asset"
    // (which would trip the auto-promote guard).
    let header = rows
        .iter()
        .find(|row| row.editor_kind.as_str() == "section-header")
        .expect("a settings section header row");
    assert_eq!(header.group.as_str(), "Physics");

    let value_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.editor_kind.as_str() != "section-header")
        .collect();
    for row in &value_rows {
        assert!(
            row.editable,
            "settings row {} must reach the UI editable",
            row.field_key
        );
        assert_eq!(
            row.component.as_str(),
            "",
            "settings row {} must carry no component",
            row.field_key
        );
        assert!(
            !row.script,
            "settings row {} must not be a script row",
            row.field_key
        );
        assert!(
            row.field_key.as_str().starts_with("physics/"),
            "settings row field_key must be category-qualified, got {}",
            row.field_key
        );
    }

    let key_of = |field_key: &str| {
        value_rows
            .iter()
            .find(|row| row.field_key.as_str() == field_key)
            .unwrap_or_else(|| panic!("missing settings row for {field_key}"))
    };
    assert_eq!(key_of("physics/gravity").editor_kind.as_str(), "vec3");
    assert_eq!(
        key_of("physics/fixed_timestep").editor_kind.as_str(),
        "text"
    );
    assert_eq!(key_of("physics/ccd_enabled").editor_kind.as_str(), "bool");
    assert_eq!(key_of("physics/alpha_mode").editor_kind.as_str(), "enum");
}

#[test]
fn selected_plain_node_flattens_visible_transform_rows() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    let snapshot = state.snapshot();
    let options = InspectorOptions::from_snapshot(&snapshot);

    let rows = snapshot
        .inspector_sections
        .iter()
        .flat_map(|section| inspector_section_rows(section, &options))
        .collect::<Vec<_>>();
    let labels = rows
        .iter()
        .map(|row| {
            if row.editor_kind.as_str() == "section-header" {
                row.group.as_str().to_string()
            } else {
                row.name.as_str().to_string()
            }
        })
        .collect::<Vec<_>>();

    assert_eq!(
        labels,
        vec![
            "Transform3D".to_string(),
            "Position".to_string(),
            "Rotation".to_string(),
            "Scale".to_string(),
        ],
        "plain selected nodes must show Transform fields, not just folded section headers",
    );
    assert!(rows.iter().any(|row| row.field_key.as_str() == "position"));
    assert!(rows.iter().any(|row| row.field_key.as_str() == "rotation"));
    assert!(rows.iter().any(|row| row.field_key.as_str() == "scale"));

    // A 3D node's Transform rows are upgraded to the multi-channel widgets.
    let row_kind = |name: &str| {
        rows.iter()
            .find(|row| row.group.as_str() == "Transform3D" && row.name.as_str() == name)
            .unwrap_or_else(|| panic!("missing Transform/{name} row"))
            .editor_kind
            .as_str()
            .to_string()
    };
    assert_eq!(row_kind("Position"), "vec3");
    // Rotation stores a quaternion but edits as Euler degrees, reusing the
    // vec3-shaped 3-channel widget (see value_format::format_euler_degrees).
    assert_eq!(row_kind("Rotation"), "euler");
    assert_eq!(row_kind("Scale"), "vec3");
}

/// A 2D node's Transform rows reach the UI with their native 2D widget shape:
/// `vec2` Position/Scale and a scalar `text` Rotation. The sink's 3D-shape
/// upgrade keys on the channel count, so it never clobbers the 2D rows.
#[test]
fn selected_2d_node_keeps_native_2d_transform_widgets() {
    use acacia_node::Transform2DData;

    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Sprite", None, 0).with_transform_2d(
        Transform2DData {
            position: [3.0, 4.0],
            rotation: 1.5,
            scale: [2.0, 0.5],
        },
    )]);
    state.select_node("node-1");
    let snapshot = state.snapshot();
    let options = InspectorOptions::from_snapshot(&snapshot);

    let rows = snapshot
        .inspector_sections
        .iter()
        .flat_map(|section| inspector_section_rows(section, &options))
        .collect::<Vec<_>>();

    let row = |name: &str| {
        rows.iter()
            .find(|row| row.group.as_str() == "Transform2D" && row.name.as_str() == name)
            .unwrap_or_else(|| panic!("missing Transform/{name} row"))
            .clone()
    };

    let position = row("Position");
    assert_eq!(position.editor_kind.as_str(), "vec2");
    assert_eq!(position.value_x.as_str(), "3.000");
    assert_eq!(position.value_y.as_str(), "4.000");
    assert_eq!(position.field_key.as_str(), "position");

    let rotation = row("Rotation");
    assert_eq!(rotation.editor_kind.as_str(), "text");
    assert_eq!(rotation.value.as_str(), "1.500");
    assert_eq!(rotation.field_key.as_str(), "rotation");

    let scale = row("Scale");
    assert_eq!(scale.editor_kind.as_str(), "vec2");
    assert_eq!(scale.value_x.as_str(), "2.000");
    assert_eq!(scale.value_y.as_str(), "0.500");
}

#[test]
fn debug_inspector_mode_includes_internal_node_section() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    let normal = state.snapshot();
    let options = InspectorOptions::from_snapshot(&normal);
    let normal_labels = normal
        .inspector_sections
        .iter()
        .flat_map(|section| inspector_section_rows_for_mode(section, &options, false))
        .map(|row| row.group.as_str().to_string())
        .collect::<Vec<_>>();
    assert!(!normal_labels.iter().any(|label| label == "Node"));

    state.set_inspector_debug(true);
    let debug = state.snapshot();
    let options = InspectorOptions::from_snapshot(&debug);
    let debug_labels = debug
        .inspector_sections
        .iter()
        .flat_map(|section| inspector_section_rows_for_mode(section, &options, true))
        .map(|row| {
            if row.editor_kind.as_str() == "section-header" {
                row.group.as_str().to_string()
            } else {
                row.name.as_str().to_string()
            }
        })
        .collect::<Vec<_>>();

    assert!(debug_labels.iter().any(|label| label == "Node"));
    assert!(debug_labels.iter().any(|label| label == "Id"));
    assert!(debug_labels.iter().any(|label| label == "Parent"));
    assert!(debug_labels.iter().any(|label| label == "Order"));
}

#[test]
fn overridden_field_row_carries_revert_value() {
    let mut field = ref_field("text", "50");
    field.is_overridden = true;
    field.revert_value = Some("100".to_string());
    let row = inspector_row(&field, &options(&[], &[]));
    assert!(row.is_overridden);
    assert_eq!(row.revert_value.as_str(), "100");
}

#[test]
fn plain_field_row_is_not_overridden() {
    let row = inspector_row(&ref_field("text", "1"), &options(&[], &[]));
    assert!(!row.is_overridden);
    assert_eq!(row.revert_value.as_str(), "");
    assert_eq!(row.selected_index, -1);
}

#[test]
fn enum_row_carries_selected_variant_index() {
    let mut field = ref_field("enum", "Smooth");
    field.enum_variants = vec!["Linear".to_string(), "Smooth".to_string()];
    let row = inspector_row(&field, &options(&[], &[]));

    assert_eq!(row.selected_index, 1);
}

#[test]
fn flags_row_decodes_mask_into_summary_and_raw_value() {
    // A layer-mask row arrives with the raw decimal mask in `value` and the 32
    // resolved layer names in `enum_variants`. The sink surfaces the raw mask
    // through `raw_value` (for the checklist popup to decode per bit) and shows
    // the decoded summary in `value`, keeping the "flags" kind for the widget.
    let mut field = ref_field("flags", "5");
    field.enum_variants = vec![
        "Default".to_string(),
        "Player".to_string(),
        "Enemy".to_string(),
    ];
    let row = inspector_row(&field, &options(&[], &[]));
    assert_eq!(row.editor_kind.as_str(), "flags");
    // bits 0 and 2 set -> "Default" plus one overflow.
    assert_eq!(row.value.as_str(), "Default (+1)");
    assert_eq!(row.raw_value.as_str(), "5");
    // The names list reaches the popup through the variants model.
    assert_eq!(row.variants.row_count(), 3);
}

#[test]
fn flags_row_renders_none_for_empty_mask() {
    let field = ref_field("flags", "0");
    let row = inspector_row(&field, &options(&[], &[]));
    assert_eq!(row.value.as_str(), "None");
    assert_eq!(row.raw_value.as_str(), "0");
}

#[test]
fn plain_field_row_is_not_an_array_element() {
    // Non-array rows carry the sentinel -1 so the shell renders no structure
    // buttons; the rgba/section-header rows must too.
    let row = inspector_row(&ref_field("text", "1"), &options(&[], &[]));
    assert_eq!(row.array_index, -1);
}

#[test]
fn array_element_row_passes_index_through() {
    // An expanded element row carries its 0-based index so the shell can wire
    // the move/remove buttons to the right slot.
    let mut field = ref_field("vec3", "1, 2, 3");
    field.name = "[2]".to_string();
    field.field_key = "waypoints[2]".to_string();
    field.array_index = 2;
    let row = inspector_row(&field, &options(&[], &[]));
    assert_eq!(row.array_index, 2);
    assert_eq!(row.field_key.as_str(), "waypoints[2]");
    assert_eq!(row.editor_kind.as_str(), "vec3");
}

#[test]
fn array_header_row_reaches_the_ui_unfiltered() {
    // The "array-header" kind is unknown to the sink's per-kind rewrites; it
    // must pass through verbatim (with -1 index and the count as value) so the
    // shell's array-header branch can render it.
    let mut field = ref_field("array-header", "3");
    field.name = "Waypoints".to_string();
    field.field_key = "waypoints".to_string();
    let row = inspector_row(&field, &options(&[], &[]));
    assert_eq!(row.editor_kind.as_str(), "array-header");
    assert_eq!(row.value.as_str(), "3");
    assert_eq!(row.field_key.as_str(), "waypoints");
    assert_eq!(row.array_index, -1);
    assert!(row.editable);
}

#[test]
fn integer_row_reaches_the_ui_unfiltered() {
    // The "int" kind is a plain scalar: the sink does not rewrite its value or
    // kind, and the Transform vec/quat upgrade (which keys on "text") must not
    // mistake it for a multi-channel row. It reaches the UI verbatim so the
    // shell's digit-only integer field renders it.
    let mut field = ref_field("int", "42");
    field.name = "Layers".to_string();
    field.field_key = "layers".to_string();
    field.component = "CharacterController3D".to_string();
    let row = inspector_row(&field, &options(&[], &[]));
    assert_eq!(row.editor_kind.as_str(), "int");
    assert_eq!(row.value.as_str(), "42");
    assert_eq!(row.field_key.as_str(), "layers");
    assert_eq!(row.array_index, -1);
    assert!(row.editable);
}

#[test]
fn folder_row_labels_root_as_assets_and_marks_selection() {
    let root = FolderNode {
        path: String::new(),
        name: String::new(),
        depth: 0,
        asset_count: 3,
        has_children: true,
    };
    // The root's display name is substituted for the empty segment, and it is
    // selected when the browser is scoped to "".
    let row = folder_row(&root, "");
    assert_eq!(row.path.as_str(), "");
    assert_eq!(row.name.as_str(), "Assets");
    assert_eq!(row.asset_count, 3);
    assert!(row.selected);

    let child = FolderNode {
        path: "textures/ui".to_string(),
        name: "ui".to_string(),
        depth: 2,
        asset_count: 2,
        has_children: false,
    };
    // A nested folder keeps its own name and is selected only when it is the
    // scoped folder.
    let row = folder_row(&child, "textures/ui");
    assert_eq!(row.path.as_str(), "textures/ui");
    assert_eq!(row.name.as_str(), "ui");
    assert_eq!(row.depth, 2);
    assert!(row.selected);
    assert!(!folder_row(&child, "textures").selected);
}

#[test]
fn selected_asset_fields_derives_strip_strings_including_joined_labels() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("asset-1", "Hero", "Texture", "art/hero.png")
            .with_labels(vec!["enemy".to_string(), "boss".to_string()]),
        AssetEntry::new("asset-2", "Brick", "Texture", "art/brick.png"),
    ]);
    state.select_asset("asset-1");
    let snapshot = state.snapshot();

    let fields = selected_asset_fields(&snapshot);
    assert_eq!(fields.name, "Hero");
    assert_eq!(fields.kind, "Texture");
    assert_eq!(fields.path, "art/hero.png");
    // `with_labels` normalizes (sorts/dedupes); the strip joins with ", ".
    assert_eq!(fields.labels, "boss, enemy");
}

#[test]
fn selected_asset_fields_are_empty_for_no_labels_and_no_selection() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "Brick",
        "Texture",
        "art/brick.png",
    )]);

    // A selected asset with no labels yields an empty labels string.
    state.select_asset("asset-1");
    let snapshot = state.snapshot();
    let fields = selected_asset_fields(&snapshot);
    assert_eq!(fields.name, "Brick");
    assert_eq!(fields.labels, "");

    // No selection yields all-empty fields.
    state.clear_selection();
    let snapshot = state.snapshot();
    let fields = selected_asset_fields(&snapshot);
    assert_eq!(fields.name, "");
    assert_eq!(fields.kind, "");
    assert_eq!(fields.path, "");
    assert_eq!(fields.state, "");
    assert_eq!(fields.labels, "");
}

fn names(assets: &[&AssetEntry]) -> Vec<String> {
    let mut names = assets.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn filtered_assets_empty_filter_is_folder_scoped_non_recursive() {
    let assets = vec![
        AssetEntry::new("a", "Hero", "Texture", "art/hero.png"),
        AssetEntry::new("b", "Brick", "Texture", "art/brick.png"),
        // Lives in a subfolder of "art"; must NOT appear with an empty filter.
        AssetEntry::new("c", "Button", "Texture", "art/ui/button.png"),
    ];

    // Empty and whitespace-only filters both keep the non-recursive grid.
    for filter in ["", "   "] {
        let rows = filtered_assets_in_folder(&assets, "art", filter);
        assert_eq!(names(&rows), vec!["Brick", "Hero"]);
    }
}

#[test]
fn filtered_assets_non_empty_filter_is_global_path_or_name_search() {
    let assets = vec![
        AssetEntry::new("a", "Hero", "Texture", "art/hero.png"),
        AssetEntry::new("b", "Brick", "Texture", "art/brick.png"),
        AssetEntry::new("c", "Button", "Texture", "art/ui/button.png"),
        AssetEntry::new("d", "Brush", "Texture", "tools/brush.png"),
        AssetEntry::new(
            "e",
            "Idle",
            "AnimationClip2D",
            "sprites/sword1__idle_down.acaciadata",
        ),
        AssetEntry::new(
            "f",
            "Cache",
            "TextAsset",
            "scripts/.acacia-cache/obj/cache.txt",
        ),
    ];

    // Non-empty search is global, not scoped to the selected folder.
    let rows = filtered_assets_in_folder(&assets, "art", "B");
    assert_eq!(names(&rows), vec!["Brick", "Brush", "Button"]);

    // Different casing and path-only matches work, so Browser Quest clips are
    // reachable without first opening the sprites folder.
    let rows = filtered_assets_in_folder(&assets, "art", "SWORD1");
    assert_eq!(names(&rows), vec!["Idle"]);

    // Generated cache files remain hidden from search.
    assert!(filtered_assets_in_folder(&assets, "", "cache").is_empty());

    // No match yields an empty grid.
    assert!(filtered_assets_in_folder(&assets, "art", "zzz").is_empty());
}

#[test]
fn parse_swatch_color_handles_rgba_rgb_and_invalid() {
    assert_eq!(
        parse_swatch_color("0.2, 0.4, 0.6, 1"),
        Color::from_argb_f32(1.0, 0.2, 0.4, 0.6)
    );
    assert_eq!(
        parse_swatch_color("0.2, 0.4, 0.6"),
        Color::from_argb_f32(1.0, 0.2, 0.4, 0.6)
    );
    let transparent = Color::from_argb_u8(0, 0, 0, 0);
    assert_eq!(parse_swatch_color(""), transparent);
    assert_eq!(parse_swatch_color("0.2, oops, 0.6"), transparent);
    assert_eq!(parse_swatch_color("0.1, 0.2"), transparent);
}

#[test]
fn css_swatch_color_handles_hex_and_named_values() {
    assert_eq!(
        css_swatch_color("#3c2a1f"),
        Color::from_argb_u8(255, 0x3c, 0x2a, 0x1f)
    );
    assert_eq!(
        css_swatch_color("#fff"),
        Color::from_argb_u8(255, 255, 255, 255)
    );
    assert_eq!(
        css_swatch_color("white"),
        Color::from_argb_u8(255, 255, 255, 255)
    );
    assert_eq!(
        css_swatch_color("transparent"),
        Color::from_argb_u8(0, 0, 0, 0)
    );
}

#[test]
fn color_row_derives_swatch_and_keeps_raw_value() {
    let field = ref_field("color", "0.2, 0.4, 0.6, 1");
    let row = inspector_row(&field, &options(&[], &[]));

    assert_eq!(row.value.as_str(), "0.2, 0.4, 0.6, 1");
    assert_eq!(row.swatch_color, Color::from_argb_f32(1.0, 0.2, 0.4, 0.6));
    // Non-reference rows never carry a raw reference value.
    assert_eq!(row.raw_value.as_str(), "");
}

#[test]
fn asset_row_resolves_label_and_carries_raw_value() {
    let assets = vec![
        AssetEntry::new("asset-1", "Hero", "Texture", "art/hero.png"),
        AssetEntry::new("asset-2", "Brick", "Texture", "art/brick.png"),
    ];
    let field = ref_field("asset", "asset-2");
    let row = inspector_row(&field, &options(&assets, &[]));

    // The inline slot shows the human label; `raw_value` carries the UUID the
    // searchable picker highlights.
    assert_eq!(row.value.as_str(), "Brick");
    assert_eq!(row.raw_value.as_str(), "asset-2");
}

#[test]
fn asset_row_shows_none_for_unset_reference() {
    let assets = vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "Texture",
        "art/hero.png",
    )];
    let field = ref_field("asset", "");
    let row = inspector_row(&field, &options(&assets, &[]));

    // An empty id is the unset state, not a dangling reference: it reads
    // "None" like the picker's clear entry instead of "missing:".
    assert_eq!(row.value.as_str(), "None");
    assert_eq!(row.raw_value.as_str(), "");
}

#[test]
fn asset_row_marks_dangling_reference() {
    let assets = vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "Texture",
        "art/hero.png",
    )];
    let field = ref_field("asset", "ghost-id");
    let row = inspector_row(&field, &options(&assets, &[]));

    assert!(
        row.value.as_str().starts_with("missing:"),
        "dangling asset id should surface as a missing marker, got {:?}",
        row.value.as_str()
    );
    // The raw (unresolved) id is still carried so the picker reflects the
    // dangling selection rather than silently showing "None".
    assert_eq!(row.raw_value.as_str(), "ghost-id");
}

#[test]
fn asset_kind_icon_maps_known_kinds_to_heroicon_tokens() {
    // Registry type names and path-inferred kinds both resolve to a glyph.
    assert_eq!(asset_kind_icon("Data"), "circle-stack");
    assert_eq!(asset_kind_icon("acaciadata"), "circle-stack");
    assert_eq!(asset_kind_icon("Texture"), "photo");
    assert_eq!(asset_kind_icon("Sprite"), "photo");
    assert_eq!(asset_kind_icon("Image"), "photo");
    assert_eq!(asset_kind_icon("TextureAtlas"), "photo");
    assert_eq!(asset_kind_icon("Mesh"), "cube");
    assert_eq!(asset_kind_icon("Model"), "cube");
    assert_eq!(asset_kind_icon("AudioClip"), "musical-note");
    assert_eq!(asset_kind_icon("Audio"), "musical-note");
    assert_eq!(asset_kind_icon("AnimationClip2D"), "film");
    assert_eq!(asset_kind_icon("AnimationClip3D"), "film");
    assert_eq!(asset_kind_icon("Material"), "swatch");
    assert_eq!(asset_kind_icon("Node"), "globe-alt");
    assert_eq!(asset_kind_icon("Script"), "document-text");
    assert_eq!(asset_kind_icon("Tileset"), "map");
    assert_eq!(asset_kind_icon("TileData"), "map");
    assert_eq!(asset_kind_icon("UIDocument"), "rectangle-group");
}

#[test]
fn asset_kind_icon_falls_back_to_document_for_unmatched_kinds() {
    // Text/binary assets, project/solution files, sub-asset kinds, and anything
    // without a fitting Heroicon all share the generic document glyph rather
    // than stretching a metaphor.
    for kind in [
        "TextAsset",
        "BinaryAsset",
        "Script Project",
        "Solution",
        "CompiledAnimationGraph",
        "MorphTargetData",
        "Node File",
        "Totally Unknown",
        "",
    ] {
        assert_eq!(
            asset_kind_icon(kind),
            "document",
            "unmatched kind {kind:?} should fall back to document"
        );
    }
}

#[test]
fn asset_row_carries_kind_icon_and_thumbnail_flag() {
    let thumbs = ThumbnailCache::default();
    // A non-image asset: no real preview, so the row shows its kind glyph.
    let data = AssetEntry::new("d1", "Goblin", "Data", "data/goblin.acaciadata");
    let data_row = asset_row(&data, "", &thumbs, "/unused");
    assert_eq!(data_row.icon.as_str(), "circle-stack");
    assert!(!data_row.has_thumbnail);

    // An image asset: a decoded preview exists, so the row keeps the thumbnail
    // and the per-kind glyph is suppressed by `has_thumbnail`.
    let texture = AssetEntry::new("t1", "Hero", "Texture", "art/hero.png");
    let texture_row = asset_row(&texture, "", &thumbs, "/unused");
    assert_eq!(texture_row.icon.as_str(), "photo");
    assert!(texture_row.has_thumbnail);

    // A video clip: a decoded poster frame exists, so the tile must show it
    // rather than fall back to the kind glyph. (Regression guard: the flag
    // must track `is_video_asset`, not just `is_image_path`.)
    let clip = AssetEntry::new("v1", "Intro", "VideoClip", "videos/intro.avi");
    let clip_row = asset_row(&clip, "", &thumbs, "/unused");
    assert!(
        clip_row.has_thumbnail,
        "a VideoClip row must advertise its poster thumbnail"
    );
}

#[test]
fn asset_icon_keys_on_data_type_over_kind() {
    // Game data assets register under their concrete type name, which the
    // kind table cannot enumerate — the harvested data type must win.
    let typed = AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata")
        .with_data_type_name("WeaponStatsData");
    assert_eq!(asset_icon(&typed), "circle-stack");

    let untyped = AssetEntry::new("t1", "Hero", "Texture", "art/hero.png");
    assert_eq!(asset_icon(&untyped), "photo");
}

#[test]
fn asset_data_type_label_collapses_self_typed_kind() {
    let self_typed = AssetEntry::new("d1", "axe", "WeaponStatsData", "data/axe.acaciadata")
        .with_data_type_name("WeaponStatsData");
    assert_eq!(asset_data_type_label(&self_typed), "WeaponStatsData (Data)");

    let plain_kind = AssetEntry::new("d2", "axe", "Data", "data/axe.acaciadata")
        .with_data_type_name("WeaponStatsData");
    assert_eq!(asset_data_type_label(&plain_kind), "WeaponStatsData (Data)");

    let non_data = AssetEntry::new("t1", "Hero", "Texture", "art/hero.png");
    assert_eq!(asset_data_type_label(&non_data), "");
}

/// Collect the ids of the assets a kind filter keeps, for terse assertions.
fn filtered_ids(assets: &[AssetEntry], asset_kind: &str) -> Vec<String> {
    filter_assets_by_kind(assets, asset_kind)
        .into_iter()
        .map(|asset| asset.id.clone())
        .collect()
}

#[test]
fn texture_asset_ref_matches_texture_kind() {
    // `AssetRef<TextureAsset>` metadata is emitted with catalog key "Texture".
    let assets = vec![
        AssetEntry::new("tex", "Hero", "Texture", "art/hero.png"),
        AssetEntry::new("mesh", "Crate", "Mesh", "art/crate.obj"),
    ];
    assert_eq!(filtered_ids(&assets, "Texture"), vec!["tex"]);
}

#[test]
fn node_asset_ref_matches_canonical_node_kind() {
    // `AssetRef<NodeAsset>` metadata is emitted with catalog key "Node".
    let assets = vec![
        AssetEntry::new("old", "Level", "Node File", "worlds/level.acacia"),
        AssetEntry::new("imported", "NodeAsset", "Node", "worlds/node_asset.acacia"),
        AssetEntry::new("tex", "Hero", "Texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "Node"), vec!["imported"]);
}

#[test]
fn concrete_data_type_ref_matches_its_own_type_name() {
    // `AssetRef<WeaponStatsData>` matches a data asset registered under that
    // concrete type name, but not an unrelated data type.
    let assets = vec![
        AssetEntry::new("weapon", "Axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData"),
        AssetEntry::new("dialog", "Intro", "DialogData", "data/intro.acaciadata")
            .with_data_type_name("DialogData"),
    ];
    assert_eq!(filtered_ids(&assets, "WeaponStatsData"), vec!["weapon"]);
}

#[test]
fn acacia_data_ref_matches_all_data_assets() {
    // `AssetRef<AcaciaData>` is the base data reference: it accepts BOTH a
    // path-inferred "Data" asset and a concrete typed one (data_type_name set),
    // but not a non-data asset.
    let assets = vec![
        AssetEntry::new("plain", "Levels", "Data", "data/levels.acaciadata"),
        AssetEntry::new("typed", "Axe", "WeaponStatsData", "data/axe.acaciadata")
            .with_data_type_name("WeaponStatsData"),
        AssetEntry::new("tex", "Hero", "Texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "AcaciaData"), vec!["plain", "typed"]);
}

#[test]
fn material_asset_ref_matches_material_variants() {
    // `AssetRef<MaterialAsset>` is the base material reference: it accepts
    // authored material variants, but not unrelated data or texture assets.
    let assets = vec![
        AssetEntry::new(
            "unlit",
            "Flat",
            "acacia.material.unlit",
            "materials/flat.acaciadata",
        ),
        AssetEntry::new(
            "pbr",
            "Rock",
            "acacia.material.pbr",
            "materials/rock.acaciadata",
        ),
        AssetEntry::new("data", "Stats", "Data", "data/stats.acaciadata"),
        AssetEntry::new("tex", "Hero", "Texture", "art/hero.png"),
    ];
    assert_eq!(filtered_ids(&assets, "Material"), vec!["unlit", "pbr"]);
}

#[test]
fn entity_row_resolves_name_and_carries_raw_value() {
    let nodes = vec![
        node("node-1", "Camera", None, 0),
        node("node-2", "Light", None, 1),
    ];
    let field = ref_field("node", "node-2");
    let row = inspector_row(&field, &options(&[], &nodes));

    assert_eq!(row.value.as_str(), "Light");
    assert_eq!(row.raw_value.as_str(), "node-2");
}

#[test]
fn entity_row_marks_dangling_reference() {
    let nodes = vec![node("node-1", "Camera", None, 0)];
    let field = ref_field("node", "ghost-id");
    let row = inspector_row(&field, &options(&[], &nodes));

    assert!(
        row.value.as_str().starts_with("missing:"),
        "dangling node id should surface as a missing marker, got {:?}",
        row.value.as_str()
    );
    assert_eq!(row.raw_value.as_str(), "ghost-id");
}

#[test]
fn reference_options_switch_source_list_on_kind() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![
        node("node-1", "Camera", None, 0),
        node("node-2", "Light", None, 1),
    ]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "Texture",
        "art/hero.png",
    )]);
    let snapshot = state.snapshot();

    // "asset" with no expected kind and an empty filter -> the folder tree:
    // a folder branch row followed by its asset leaf (after the leading None).
    // Depth mirrors the asset-browser convention: the implicit root is 0, so a
    // top-level folder ("art") sits at depth 1 and its direct assets at depth 2.
    assert_eq!(
        ref_option_tree(&reference_options(
            &snapshot,
            "asset",
            "",
            "",
            &no_collapsed()
        )),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("art".to_string(), "art".to_string(), 1, true),
            ("Hero".to_string(), "asset-1".to_string(), 2, false),
        ]
    );
    // "node" -> the node tree (depth-annotated), after the leading None.
    assert_eq!(
        ref_option_tree(&reference_options(
            &snapshot,
            "node",
            "",
            "",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("Camera".to_string(), "node-1".to_string(), 0, false),
            ("Light".to_string(), "node-2".to_string(), 0, false),
        ]
    );
    // An unknown kind yields only the None row, so the picker can still clear.
    assert_eq!(
        ref_option_pairs(&reference_options(&snapshot, "", "", "", &HashSet::new())),
        vec![("None".to_string(), String::new())]
    );
}

#[test]
fn reference_options_filter_is_case_insensitive_substring_and_keeps_none() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![
        node("node-1", "Camera", None, 0),
        node("node-2", "Light", None, 1),
    ]);
    let snapshot = state.snapshot();

    // The None row is always present; the filter matches the label, ignoring
    // case, as a substring. A filtered node picker flattens to depth-0 leaves.
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "",
            "lig",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Light".to_string(), "node-2".to_string()),
        ]
    );
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "",
            "CAM",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Camera".to_string(), "node-1".to_string()),
        ]
    );
    // A filter that matches nothing still leaves the None row to clear with.
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "",
            "zzz",
            &HashSet::new()
        )),
        vec![("None".to_string(), String::new())]
    );
}

#[test]
fn reference_options_filter_assets_by_expected_kind() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("tex-1", "Hero", "Texture", "art/hero.png"),
        AssetEntry::new("mat-1", "Brick", "Material", "art/brick.acacia-material"),
        AssetEntry::new("tex-2", "Sky", "Texture", "art/sky.png"),
    ]);
    let snapshot = state.snapshot();

    // A "Texture" field lists only the two textures, in name order; the
    // material is hidden.
    let texture = reference_options(&snapshot, "asset", "Texture", "", &no_collapsed());
    let texture_leaves: Vec<String> = texture
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        texture_leaves,
        vec!["tex-1".to_string(), "tex-2".to_string()]
    );

    // No expected kind -> every asset (the material reappears), in name order.
    let any = reference_options(&snapshot, "asset", "", "", &no_collapsed());
    let any_leaves: Vec<String> = any
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        any_leaves,
        vec![
            "mat-1".to_string(),
            "tex-1".to_string(),
            "tex-2".to_string()
        ]
    );
}

#[test]
fn reference_options_kind_filter_stays_empty_when_nothing_matches() {
    // The descriptor names a kind no asset in the project carries. This must
    // stay empty after the None row so stale metadata does not silently pick
    // from the wrong asset type.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "mesh-1",
        "Cube",
        "Mesh",
        "meshes/cube.mesh",
    )]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "asset", "AnimationClip", "", &no_collapsed());
    let leaf_values: Vec<String> = rows
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert!(leaf_values.is_empty());
}

#[test]
fn reference_options_acacia_data_kind_matches_data_assets() {
    // `AssetRef<AcaciaData>` is the explicit base data-asset reference, so a
    // Data asset shows for an AcaciaData field.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("data-1", "Levels", "Data", "data/levels.acaciadata"),
        AssetEntry::new("tex-1", "Hero", "Texture", "art/hero.png"),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "asset", "AcaciaData", "", &no_collapsed());
    let leaf_values: Vec<String> = rows
        .iter()
        .filter(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(leaf_values, vec!["data-1".to_string()]);
}

#[test]
fn reference_options_prune_empty_folders_and_honor_collapse() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("tex-1", "Hero", "Texture", "art/sprites/hero.png"),
        AssetEntry::new(
            "mat-1",
            "Brick",
            "Material",
            "art/mats/brick.acacia-material",
        ),
    ]);
    let snapshot = state.snapshot();

    // For a Texture field, only `art/sprites` holds a candidate; `art/mats`
    // (material-only) is pruned from the tree entirely.
    let full = reference_options(&snapshot, "asset", "Texture", "", &no_collapsed());
    let folder_paths: Vec<String> = full
        .iter()
        .filter(|row| row.is_folder)
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        folder_paths,
        vec!["art".to_string(), "art/sprites".to_string()],
        "the material-only folder is pruned for a texture field"
    );

    // Collapsing `art/sprites` hides its asset leaf (and the leaf only — the
    // branch row itself stays so it can be re-expanded).
    let mut collapsed = HashSet::new();
    collapsed.insert("art/sprites".to_string());
    let collapsed_rows = reference_options(&snapshot, "asset", "Texture", "", &collapsed);
    assert!(
        collapsed_rows
            .iter()
            .all(|row| row.value.as_str() != "tex-1"),
        "a collapsed folder must not list its assets"
    );
    assert!(
        collapsed_rows
            .iter()
            .any(|row| row.is_folder && row.value.as_str() == "art/sprites"),
        "the collapsed folder's own branch row stays visible"
    );
}

#[test]
fn reference_options_group_subassets_under_their_owning_file_branch() {
    // The BrowserQuest shape: a SpriteRenderer2D "Sprite" field whose only
    // candidates are sub-assets packed in `.png` sheets (path `<file>#<name>`).
    // The unsearched tree must not be empty: each sheet renders as a
    // collapsible file branch in its real folder, with its sprites as leaves.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "spr-1",
            "idle_0",
            "Sprite",
            "sprites/clotharmor.png#sprite/idle_0",
        ),
        AssetEntry::new(
            "spr-2",
            "idle_down_0",
            "Sprite",
            "sprites/agent.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "spr-3",
            "idle_right_0",
            "Sprite",
            "sprites/agent.png#sprite/idle_right_0",
        ),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "asset", "Sprite", "", &no_collapsed());
    // The folder, two file branches (sorted by file name: agent before
    // clotharmor), and every sprite leaf — never just the lone None row.
    assert_eq!(
        ref_option_tree(&rows),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("sprites".to_string(), "sprites".to_string(), 1, true),
            (
                "agent.png".to_string(),
                "sprites/agent.png".to_string(),
                2,
                true
            ),
            ("idle_down_0".to_string(), "spr-2".to_string(), 3, false),
            ("idle_right_0".to_string(), "spr-3".to_string(), 3, false),
            (
                "clotharmor.png".to_string(),
                "sprites/clotharmor.png".to_string(),
                2,
                true,
            ),
            ("idle_0".to_string(), "spr-1".to_string(), 3, false),
        ],
        "sub-assets group under a collapsible file branch in their real folder"
    );
    // A chosen sub-asset leaf commits the same raw value (the asset id) the
    // flat search path commits, so picking from either source agrees.
    let searched = reference_options(&snapshot, "asset", "Sprite", "idle_down", &no_collapsed());
    let searched_value = searched
        .iter()
        .find(|row| !row.is_folder && !row.value.is_empty())
        .map(|row| row.value.to_string());
    assert_eq!(searched_value, Some("spr-2".to_string()));
}

#[test]
fn reference_options_search_matches_subasset_owner_path() {
    // BrowserQuest character sprites display as frame names such as
    // `idle_down_0`; searching for the sheet/entity name must still find the
    // packed sprite sub-assets.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "spr-goblin",
            "idle_down_0",
            "Sprite",
            "sprites/goblin.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "spr-agent",
            "idle_down_0",
            "Sprite",
            "sprites/agent.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "clip-goblin",
            "goblin__idle_down.acaciadata",
            "AnimationClip2D",
            "sprites/goblin__idle_down.acaciadata",
        ),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "asset", "Sprite", "goblin", &no_collapsed());
    assert_eq!(
        ref_option_tree(&rows),
        vec![
            ("None".to_string(), String::new(), 0, false),
            (
                "idle_down_0".to_string(),
                "spr-goblin".to_string(),
                0,
                false
            ),
        ]
    );
    let sprite = rows
        .iter()
        .find(|row| row.value.as_str() == "spr-goblin")
        .unwrap();
    assert_eq!(sprite.path.as_str(), "goblin.png");
}

#[test]
fn reference_options_collapse_file_branch_hides_only_its_subassets() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        AssetEntry::new(
            "spr-1",
            "idle_down_0",
            "Sprite",
            "sprites/agent.png#sprite/idle_down_0",
        ),
        AssetEntry::new(
            "spr-2",
            "idle_0",
            "Sprite",
            "sprites/clotharmor.png#sprite/idle_0",
        ),
    ]);
    let snapshot = state.snapshot();

    // Collapsing one sheet hides its sprite leaves only; the branch row stays
    // (so it can be re-expanded) and the sibling sheet is untouched.
    let mut collapsed = HashSet::new();
    collapsed.insert("sprites/agent.png".to_string());
    let rows = reference_options(&snapshot, "asset", "Sprite", "", &collapsed);
    assert!(
        rows.iter().all(|row| row.value.as_str() != "spr-1"),
        "a collapsed file branch must not list its sub-assets"
    );
    assert!(
        rows.iter()
            .any(|row| row.is_folder && row.value.as_str() == "sprites/agent.png" && !row.expanded),
        "the collapsed file branch's own row stays, marked not-expanded"
    );
    assert!(
        rows.iter().any(|row| row.value.as_str() == "spr-2"),
        "the sibling sheet's sub-assets remain visible"
    );

    // Collapsing the containing folder hides every file branch and leaf under
    // it, while the folder row itself stays.
    let mut folder_collapsed = HashSet::new();
    folder_collapsed.insert("sprites".to_string());
    let folder_rows = reference_options(&snapshot, "asset", "Sprite", "", &folder_collapsed);
    assert!(
        folder_rows
            .iter()
            .all(|row| !row.value.as_str().contains(".png")),
        "a collapsed folder hides its file branches"
    );
    assert!(
        folder_rows
            .iter()
            .any(|row| row.is_folder && row.value.as_str() == "sprites"),
        "the collapsed folder's own row stays"
    );
}

#[test]
fn reference_options_keep_folders_with_only_subasset_descendants() {
    // A folder reachable only through sub-assets (no top-level candidate of the
    // expected kind lives in it) must survive pruning, since its file branches
    // hold valid candidates.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        // A nested folder whose only Sprite candidates are sub-assets.
        AssetEntry::new(
            "spr-1",
            "tile_0",
            "Sprite",
            "art/tiles/sheet.png#sprite/tile_0",
        ),
        // An unrelated material-only folder, which must still be pruned.
        AssetEntry::new(
            "mat-1",
            "Brick",
            "Material",
            "art/mats/brick.acacia-material",
        ),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "asset", "Sprite", "", &no_collapsed());
    let folder_paths: Vec<String> = rows
        .iter()
        .filter(|row| row.is_folder && !row.value.as_str().contains(".png"))
        .map(|row| row.value.to_string())
        .collect();
    assert_eq!(
        folder_paths,
        vec!["art".to_string(), "art/tiles".to_string()],
        "the sub-asset-only folder chain survives; the material-only folder is pruned"
    );
    assert!(
        rows.iter().any(|row| row.value.as_str() == "spr-1"),
        "the sub-asset under the kept folder is selectable"
    );
}

#[test]
fn reference_options_node_tree_is_depth_annotated() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![
        node("root", "Root", None, 0),
        node("child", "Child", Some("root"), 0),
        node("grandchild", "Grandchild", Some("child"), 0),
    ]);
    let snapshot = state.snapshot();

    let rows = reference_options(&snapshot, "node", "", "", &HashSet::new());
    assert_eq!(
        ref_option_tree(&rows),
        vec![
            ("None".to_string(), String::new(), 0, false),
            ("Root".to_string(), "root".to_string(), 0, false),
            ("Child".to_string(), "child".to_string(), 1, false),
            ("Grandchild".to_string(), "grandchild".to_string(), 2, false),
        ],
        "the node picker mirrors the world hierarchy's indentation"
    );
}

#[test]
fn script_field_sets_script_flag_on_row() {
    let mut field = ref_field("text", "3");
    field.is_script = true;
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "text");
    assert_eq!(row.value.as_str(), "3");
}

#[test]
fn component_field_leaves_script_flag_clear_on_row() {
    let field = ref_field("text", "3");
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(!row.script);
}

#[test]
fn script_array_header_row_carries_script_flag_for_routing() {
    // The "array-header" row of a script array must keep `script` set so the
    // inspector's add button routes `edit-array` to the script-array path
    // ("script") rather than the component-array path.
    let mut field = ref_field("array-header", "2");
    field.is_script = true;
    field.name = "Scores".to_string();
    field.field_key = "scores".to_string();
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "array-header");
    assert_eq!(row.field_key.as_str(), "scores");
    assert_eq!(row.array_index, -1);
}

#[test]
fn script_array_element_row_carries_script_flag_and_index() {
    // An expanded script array element row keeps `script` set (so its value
    // commit routes to `edit-script-field` via `name[i]`) and carries its
    // index (so the move/remove buttons route to the script-array path).
    let mut field = ref_field("int", "20");
    field.is_script = true;
    field.name = "[1]".to_string();
    field.field_key = "scores[1]".to_string();
    field.array_index = 1;
    let row = inspector_row(&field, &options(&[], &[]));

    assert!(row.script);
    assert_eq!(row.editor_kind.as_str(), "int");
    assert_eq!(row.field_key.as_str(), "scores[1]");
    assert_eq!(row.array_index, 1);
}

#[test]
fn flatten_is_pre_order_depth_annotated_and_order_respecting() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("child-b", "ChildB", Some("root"), 1),
        node("child-a", "ChildA", Some("root"), 0),
        node("grandchild", "Grandchild", Some("child-b"), 0),
    ];

    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &HashMap::new(),
    );

    let observed = rows
        .iter()
        .map(|row| (row.id.as_str().to_string(), row.depth))
        .collect::<Vec<_>>();
    assert_eq!(
        observed,
        vec![
            ("root".to_string(), 0),
            ("child-a".to_string(), 1),
            ("child-b".to_string(), 1),
            ("grandchild".to_string(), 2),
        ],
        "expected pre-order traversal with siblings sorted by order and correct depths"
    );
    // Index mirrors visible position; has-children is set on the branch nodes.
    assert_eq!(
        rows.iter().map(|row| row.index).collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    let has_children = rows
        .iter()
        .filter(|row| row.has_children)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        has_children,
        vec!["root".to_string(), "child-b".to_string()]
    );
}

#[test]
fn flatten_marks_selected_node() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("child", "Child", Some("root"), 0),
    ];

    let rows = flatten_hierarchy(
        &nodes,
        "child",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &HashMap::new(),
    );

    let selected = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(selected, vec!["child".to_string()]);
}

#[test]
fn flatten_skips_collapsed_subtrees() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("branch", "Branch", Some("root"), 0),
        node("leaf", "Leaf", Some("branch"), 0),
    ];
    let collapsed = HashSet::from(["branch".to_string()]);

    let rows = flatten_hierarchy(&nodes, "", &collapsed, &HashSet::new(), "", &HashMap::new());

    let ids = rows
        .iter()
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec!["root".to_string(), "branch".to_string()]);
    let branch = rows.iter().find(|row| row.id.as_str() == "branch").unwrap();
    assert!(
        branch.has_children,
        "a collapsed node still reports it has children"
    );
    assert!(
        !branch.expanded,
        "the collapsed node is marked not-expanded"
    );
}

#[test]
fn flatten_carries_node_issue_summary_in_tree_and_filter_modes() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_component_manifest(acacia_api_desc::DescriptorManifest::new());
    let mut node = node("root", "Root", None, 0);
    node.components.insert(
        "SpriteRenderer2D".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    state.set_nodes(vec![node]);
    let snapshot = state.snapshot();
    let issues = hierarchy_issue_summaries(&snapshot.diagnostics);

    let rows = flatten_hierarchy(
        &snapshot.nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &issues,
    );
    assert_eq!(rows[0].issue_count, 1);
    assert!(rows[0].issue_tooltip.contains("SpriteRenderer2D"));

    let filtered = flatten_hierarchy(
        &snapshot.nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "root",
        &issues,
    );
    assert_eq!(filtered[0].issue_count, 1);
    assert!(filtered[0].issue_tooltip.contains("SpriteRenderer2D"));
}

#[test]
fn flatten_multi_selection_highlights_set_when_active_is_a_member() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("a", "A", Some("root"), 0),
        node("b", "B", Some("root"), 1),
    ];
    let selected = HashSet::from(["a".to_string(), "b".to_string()]);

    // Active node `a` is in the set, so both members highlight.
    let rows = flatten_hierarchy(&nodes, "a", &HashSet::new(), &selected, "", &HashMap::new());
    let highlighted = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(highlighted, vec!["a".to_string(), "b".to_string()]);

    // A stale set whose members exclude the active node is ignored; only the
    // active node highlights.
    let rows = flatten_hierarchy(
        &nodes,
        "root",
        &HashSet::new(),
        &selected,
        "",
        &HashMap::new(),
    );
    let highlighted = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(highlighted, vec!["root".to_string()]);
}

#[test]
fn flatten_filter_matches_name_and_scripts_as_flat_list() {
    let nodes = vec![
        Node::new("root", "Root").with_parent_id(None).with_order(0),
        node_with_scripts("cam", "MainCamera", Some("root"), 0, &["CameraDriver"]),
        node_with_scripts("light", "KeyLight", Some("root"), 1, &["LightRig"]),
    ];

    // Name substring (case-insensitive), flattened to depth 0.
    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "cam",
        &HashMap::new(),
    );
    let ids = rows
        .iter()
        .map(|row| (row.id.as_str().to_string(), row.depth))
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![("cam".to_string(), 0)]);

    // `s:` prefix matches attached script names.
    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "s:light",
        &HashMap::new(),
    );
    let ids = rows
        .iter()
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec!["light".to_string()]);
}

#[test]
fn flatten_filter_matches_scripts_and_reports_script_count() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node_with_scripts(
            "scripted",
            "ControllerHost",
            Some("root"),
            0,
            &["PlayerController", "InventoryView"],
        ),
        node("plain", "Plain", Some("root"), 1),
    ];

    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "s:player",
        &HashMap::new(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id.as_str(), "scripted");
    assert_eq!(rows[0].script_count, 2);

    let rows = flatten_hierarchy(
        &nodes,
        "",
        &HashSet::new(),
        &HashSet::new(),
        "inventory",
        &HashMap::new(),
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id.as_str(), "scripted");
    assert_eq!(rows[0].script_count, 2);
}

#[test]
fn flatten_filter_still_honors_multi_selection_highlight() {
    let nodes = vec![
        node("root", "Root", None, 0),
        node("ax", "Alpha", Some("root"), 0),
        node("ay", "Alphabet", Some("root"), 1),
    ];
    let selected = HashSet::from(["ax".to_string(), "ay".to_string()]);

    // Filter narrows to the two "alpha*" matches; the multi-selection set is
    // honored within the filtered flat list when active is a member.
    let rows = flatten_hierarchy(
        &nodes,
        "ax",
        &HashSet::new(),
        &selected,
        "alpha",
        &HashMap::new(),
    );
    let highlighted = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.id.as_str().to_string())
        .collect::<Vec<_>>();
    assert_eq!(highlighted, vec!["ax".to_string(), "ay".to_string()]);
}

#[test]
fn node_kind_icon_token_maps_known_components_to_hierarchy_glyphs() {
    // Mirrors asset_kind_icon_maps_known_kinds_to_heroicon_tokens: per-kind
    // hierarchy row icons (finding N7), classified from the node's attached
    // components rather than an asset's registry type. Checked in
    // most-specific-first order: camera wins over light/mesh/UI/script if a
    // node somehow carries more than one (not a real scene shape, but the
    // classifier's own precedence should stay deterministic).
    let with_component = |name: &str| {
        let mut n = node("n", "N", None, 0);
        n.components
            .insert(name.to_string(), toml::Value::Table(toml::Table::new()));
        n
    };
    assert_eq!(node_kind_icon_token(&with_component("Camera3D")), "photo");
    assert_eq!(node_kind_icon_token(&with_component("Camera2D")), "photo");
    assert_eq!(
        node_kind_icon_token(&with_component("DirectionalLight3D")),
        "light-bulb"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("PointLight3D")),
        "light-bulb"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("SpotLight3D")),
        "light-bulb"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("MeshRenderer3D")),
        "cube"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("MeshFilter3D")),
        "cube"
    );
    assert_eq!(
        node_kind_icon_token(&with_component("UICanvas")),
        "rectangle-group"
    );
}

#[test]
fn node_kind_icon_token_falls_back_to_script_then_plain_document() {
    let plain = node("n", "N", None, 0);
    assert_eq!(node_kind_icon_token(&plain), "document");

    let scripted = node_with_scripts("n", "N", None, 0, &["Health"]);
    assert_eq!(node_kind_icon_token(&scripted), "document-text");
}

#[test]
fn flatten_hierarchy_rows_carry_the_node_kind_icon_token() {
    let mut camera = node("cam", "Cam", None, 0);
    camera.components.insert(
        "Camera3D".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    let plain = node("plain", "Plain", None, 1);

    let rows = flatten_hierarchy(
        &[camera, plain],
        "",
        &HashSet::new(),
        &HashSet::new(),
        "",
        &HashMap::new(),
    );
    let tokens = rows
        .iter()
        .map(|row| {
            (
                row.id.as_str().to_string(),
                row.icon_token.as_str().to_string(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        tokens,
        vec![
            ("cam".to_string(), "photo".to_string()),
            ("plain".to_string(), "document".to_string()),
        ]
    );
}

// --- Profiler row builders ---

use acacia_profiler::{PhaseTimings, SpanRecord, SystemTiming};
use std::time::Duration;

fn phases(update_us: f64, render_us: f64) -> PhaseTimings {
    PhaseTimings {
        early_update: Duration::ZERO,
        fixed_update: Duration::ZERO,
        update: Duration::from_secs_f64(update_us / 1_000_000.0),
        late_update: Duration::ZERO,
        pre_render: Duration::ZERO,
        render: Duration::from_secs_f64(render_us / 1_000_000.0),
        post_render: Duration::ZERO,
        fixed_update_iterations: 0,
    }
}

fn detail() -> FrameDetail {
    FrameDetail {
        frame_number: 42,
        total_us: 16_000.0,
        phases: phases(4000.0, 10000.0),
        systems: vec![
            SystemTiming {
                name: "movement".into(),
                phase: "Update".into(),
                duration_us: 1500.0,
                thread_index: 0,
            },
            SystemTiming {
                name: "render_prep".into(),
                phase: "PreRender".into(),
                duration_us: 3000.0,
                thread_index: 0,
            },
        ],
        spans: vec![
            SpanRecord {
                name: "ai".into(),
                start_us: 0.0,
                duration_us: 900.0,
                depth: 0,
                thread_id: 0,
            },
            SpanRecord {
                name: "pathfind".into(),
                start_us: 0.0,
                duration_us: 400.0,
                depth: 1,
                thread_id: 0,
            },
        ],
        gpu_passes: vec![],
    }
}

#[test]
fn frame_summary_rows_normalize_mark_budget_and_selection() {
    let summaries = vec![
        FrameSummary {
            frame_number: 1,
            total_us: 8_000.0,
        },
        FrameSummary {
            frame_number: 2,
            total_us: 20_000.0,
        },
    ];
    let rows = frame_summary_rows(&summaries, Some(2));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].frame, 1);
    // Tallest frame fills the bar; others scale against it.
    assert!((rows[1].height_frac - 1.0).abs() < 1e-6);
    assert!((rows[0].height_frac - 0.4).abs() < 1e-6);
    assert!(!rows[0].over_budget);
    assert!(rows[1].over_budget);
    assert!(rows[1].selected);
    assert!(!rows[0].selected);
}

#[test]
fn phase_rows_cover_seven_phases_with_longest_full_bar() {
    let rows = phase_rows(&detail());
    assert_eq!(rows.len(), 7);
    let render = rows.iter().find(|r| r.name.as_str() == "Render").unwrap();
    assert!((render.frac - 1.0).abs() < 1e-6);
    assert_eq!(render.ms_text.as_str(), "10.000 ms");
    let update = rows.iter().find(|r| r.name.as_str() == "Update").unwrap();
    assert!((update.frac - 0.4).abs() < 1e-6);
}

#[test]
fn system_rows_sorted_longest_first_and_normalized() {
    let rows = system_rows(&detail());
    assert_eq!(rows[0].name.as_str(), "render_prep");
    assert!((rows[0].frac - 1.0).abs() < 1e-6);
    assert!((rows[1].frac - 0.5).abs() < 1e-6);
    assert_eq!(rows[0].ms_text.as_str(), "3.000 ms");
}

#[test]
fn span_rows_preserve_depth_and_order() {
    let rows = span_rows(&detail());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].depth, 0);
    assert_eq!(rows[1].name.as_str(), "pathfind");
    assert_eq!(rows[1].depth, 1);
}

#[test]
fn gpu_pass_rows_empty_when_none_captured() {
    assert!(gpu_pass_rows(&detail()).is_empty());
}

#[test]
fn profiler_status_reports_frame_ms_and_fps() {
    let status = profiler_status(&detail());
    assert!(status.contains("Frame 42"), "got {status:?}");
    assert!(status.contains("16.00 ms"), "got {status:?}");
    assert!(status.contains("fps"), "got {status:?}");
}

fn animation_key(
    index: usize,
    lane_index: usize,
    label: &str,
    value: &str,
    time: f32,
) -> AnimationKeyView {
    AnimationKeyView {
        index,
        lane_index,
        label: label.to_string(),
        value: value.to_string(),
        source: format!("sprites/goblin.png#sprite/{value}"),
        time,
        duration: 0.125,
    }
}

fn animation_lane(
    index: usize,
    id: &str,
    group: &str,
    name: &str,
    value_kind: &str,
    keys: Vec<AnimationKeyView>,
) -> AnimationLaneView {
    AnimationLaneView {
        index,
        id: id.to_string(),
        group: group.to_string(),
        name: name.to_string(),
        value_kind: value_kind.to_string(),
        summary: format!("{} keys", keys.len()),
        keys,
    }
}

fn animation_panel(lanes: Vec<AnimationLaneView>) -> AnimationPanelView {
    AnimationPanelView {
        asset_id: "clip-id".to_string(),
        asset_name: "goblin__idle_down.acaciadata".to_string(),
        context_label: "Animator2D: goblin_24153".to_string(),
        status_label: "2 keys | 8 Hz".to_string(),
        clip_kind: "AnimationClip2D".to_string(),
        editable: true,
        duration: 0.25,
        frame_duration: 0.125,
        sample_rate: 8.0,
        loop_mode: "Loop".to_string(),
        direction: "Forward".to_string(),
        lanes,
    }
}

#[test]
fn animation_rows_flatten_lanes_and_keys_for_panel_rendering() {
    let view = animation_panel(vec![
        animation_lane(
            0,
            "sprite",
            "SpriteRenderer2D",
            "Sprite",
            "AssetRef<Sprite>",
            vec![
                animation_key(0, 0, "Frame 0", "idle_down_0", 0.0),
                animation_key(1, 0, "Frame 1", "idle_down_1", 0.125),
            ],
        ),
        animation_lane(
            1,
            "color",
            "SpriteRenderer2D",
            "Tint",
            "Color",
            vec![animation_key(0, 1, "Key 0", "white", 0.0)],
        ),
    ]);

    let (lanes, keys) = animation_rows(&view);

    assert_eq!(lanes.len(), 2);
    assert_eq!(lanes[0].index, 0);
    assert_eq!(lanes[0].lane_id.as_str(), "sprite");
    assert_eq!(lanes[0].group.as_str(), "SpriteRenderer2D");
    assert_eq!(lanes[0].name.as_str(), "Sprite");
    assert_eq!(lanes[0].value_kind.as_str(), "AssetRef<Sprite>");
    assert_eq!(lanes[0].key_count, 2);
    assert_eq!(lanes[1].lane_id.as_str(), "color");
    assert_eq!(lanes[1].key_count, 1);

    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0].index, 0);
    assert_eq!(keys[0].lane_index, 0);
    assert_eq!(keys[0].label.as_str(), "Frame 0");
    assert_eq!(keys[0].value.as_str(), "idle_down_0");
    assert_eq!(
        keys[0].source.as_str(),
        "sprites/goblin.png#sprite/idle_down_0"
    );
    assert_eq!(keys[1].index, 1);
    assert_eq!(keys[1].lane_index, 0);
    assert_eq!(keys[1].time_s, 0.125);
    assert_eq!(keys[1].duration_s, 0.125);
    assert_eq!(keys[2].index, 2);
    assert_eq!(keys[2].lane_index, 1);
    assert_eq!(keys[2].value.as_str(), "white");
}

#[test]
fn animation_rows_keep_zero_key_lanes_without_stale_key_selection() {
    let view = animation_panel(vec![
        animation_lane(0, "bones", "Skeleton", "Bone Tracks", "Summary", Vec::new()),
        animation_lane(1, "morphs", "Curves", "Morph Tracks", "Summary", Vec::new()),
    ]);

    let (lanes, keys) = animation_rows(&view);

    assert_eq!(lanes.len(), 2);
    assert_eq!(lanes[0].key_count, 0);
    assert_eq!(lanes[1].key_count, 0);
    assert!(keys.is_empty());
    assert_eq!(animation_selected_key_index(&keys, 4), -1);
    assert!(animation_selected_key(&keys, 4).is_none());
}

#[test]
fn animation_selected_key_index_preserves_valid_selection_or_selects_first_key() {
    let view = animation_panel(vec![animation_lane(
        0,
        "sprite",
        "SpriteRenderer2D",
        "Sprite",
        "AssetRef<Sprite>",
        vec![
            animation_key(0, 0, "Frame 0", "idle_down_0", 0.0),
            animation_key(1, 0, "Frame 1", "idle_down_1", 0.125),
        ],
    )]);
    let (_lanes, keys) = animation_rows(&view);

    assert_eq!(animation_selected_key_index(&keys, 1), 1);
    assert_eq!(
        animation_selected_key(&keys, 1)
            .expect("selected key detail")
            .label
            .as_str(),
        "Frame 1"
    );
    assert_eq!(animation_selected_key_index(&keys, 99), 0);
    assert!(animation_selected_key(&keys, 99).is_none());
}

#[test]
fn animation_panel_key_click_wires_selected_key_detail_and_playhead() {
    let src = include_str!("../../../ui/panels/animation.slint");
    let key_touch = src
        .find("key-touch := TouchArea")
        .expect("Animation panel must keep a key-marker TouchArea");
    let branch = &src[key_touch..];
    let clicked = branch
        .find("clicked => {")
        .expect("key-marker TouchArea must handle clicks");
    let body = &branch[clicked..];

    for token in [
        "EditorBridge.animation-selected-key-index = key.index;",
        "EditorBridge.animation-selected-key-label = key.label;",
        "EditorBridge.animation-selected-key-value = key.value;",
        "EditorBridge.animation-selected-key-source = key.source;",
        "EditorBridge.animation-selected-key-time-s = key.time-s;",
        "EditorBridge.animation-selected-key-duration-s = key.duration-s;",
        "EditorBridge.animation-playhead-s = key.time-s;",
    ] {
        assert!(
            body.contains(token),
            "key click handler must update `{token}`"
        );
    }
}

fn inspector_row_named(name: &str) -> InspectorRow {
    InspectorRow {
        name: SharedString::from(name),
        array_index: -1,
        ..Default::default()
    }
}

#[test]
fn replace_model_rows_same_length_keeps_handle_and_updates_data() {
    // The persistent inspector model the bridge holds: a same-length refresh
    // (the common case after a field commit) must update rows in place
    // without swapping the model, so ListView delegates and the focused
    // field survive.
    let model = Rc::new(VecModel::from(vec![
        inspector_row_named("alpha"),
        inspector_row_named("beta"),
    ]));
    let before = Rc::as_ptr(&model);

    replace_model_rows(
        &model,
        vec![
            inspector_row_named("alpha-2"),
            inspector_row_named("beta-2"),
        ],
    );

    assert_eq!(Rc::as_ptr(&model), before, "model handle must be preserved");
    assert_eq!(model.row_count(), 2);
    assert_eq!(model.row_data(0).unwrap().name.as_str(), "alpha-2");
    assert_eq!(model.row_data(1).unwrap().name.as_str(), "beta-2");
}

#[test]
fn replace_model_rows_different_length_replaces_contents() {
    // A length change (selection change, fold toggle, add/remove component)
    // rebuilds the contents wholesale; dropping focus there is expected.
    let model = Rc::new(VecModel::from(vec![inspector_row_named("only")]));
    let before = Rc::as_ptr(&model);

    replace_model_rows(
        &model,
        vec![
            inspector_row_named("first"),
            inspector_row_named("second"),
            inspector_row_named("third"),
        ],
    );

    assert_eq!(Rc::as_ptr(&model), before, "model handle must be preserved");
    assert_eq!(model.row_count(), 3);
    assert_eq!(model.row_data(0).unwrap().name.as_str(), "first");
    assert_eq!(model.row_data(2).unwrap().name.as_str(), "third");
}

#[test]
fn task_status_label_maps_every_job_status() {
    assert_eq!(task_status_label(&EditorJobStatus::Queued), "queued");
    assert_eq!(task_status_label(&EditorJobStatus::Running), "running");
    assert_eq!(task_status_label(&EditorJobStatus::Succeeded), "done");
    assert_eq!(task_status_label(&EditorJobStatus::Failed), "failed");
    assert_eq!(task_status_label(&EditorJobStatus::Cancelled), "cancelled");
}

#[test]
fn task_rows_map_snapshot_jobs_with_status_and_progress() {
    use acacia_editor::service::{EditorCommandErrorKind, EditorJobKind, EditorService};

    let mut service = EditorService::new();
    let running = service.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
    service.start_job(running);
    service.update_job_progress(running, 40, "Compiling.");
    let failed = service.enqueue_job(EditorJobKind::ImportAssets, "Import");
    service.start_job(failed);
    service.fail_job(
        failed,
        EditorCommandErrorKind::ExternalTool,
        "Import failed.",
    );

    let snapshot = service.snapshot();
    let rows = task_rows(&snapshot);
    assert_eq!(rows.len(), 2);

    let build = &rows[0];
    assert_eq!(build.id, running.as_u64() as i32);
    assert_eq!(build.label.as_str(), "Build Scripts");
    assert_eq!(build.status.as_str(), "running");
    assert_eq!(build.progress, 40);
    assert_eq!(build.message.as_str(), "Compiling.");
    assert!(build.is_running);
    assert!(!build.is_failed);

    let import = &rows[1];
    assert_eq!(import.status.as_str(), "failed");
    assert!(!import.is_running);
    assert!(import.is_failed);
    assert_eq!(import.message.as_str(), "Import failed. See Log.");
}

#[test]
fn task_rows_empty_for_snapshot_without_jobs() {
    let state = acacia_editor::state::EditorState::default();
    let snapshot = state.snapshot();
    assert!(task_rows(&snapshot).is_empty());
}

#[test]
fn log_rows_filter_collapse_and_keep_detail() {
    let mut snapshot = acacia_editor::state::EditorState::default().snapshot();
    snapshot.console_entries = vec![
        ConsoleEntry::info("Editor ready", "editor"),
        ConsoleEntry::warn("Missing normal map", "import"),
        ConsoleEntry::error("Script build failed\nstderr: CS0103", "scripting"),
        ConsoleEntry::error("Script build failed\nstderr: CS0103", "scripting"),
    ];
    let visible = visible_log_entries(
        &snapshot,
        LogOptions {
            show_info: false,
            show_warn: true,
            show_error: true,
            collapse_duplicates: true,
        },
    );
    assert_eq!(
        visible.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        vec![1, 2]
    );

    let row = log_row(2, &visible[1].1, true);
    assert_eq!(row.index, 2);
    assert_eq!(row.level.as_str(), "Error");
    assert_eq!(row.summary.as_str(), "Script build failed");
    assert_eq!(row.detail.as_str(), "Script build failed\nstderr: CS0103");
    assert!(row.selected);
}

#[test]
fn log_rows_include_derived_validation_diagnostics() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_component_manifest(acacia_api_desc::DescriptorManifest::new());
    state.report_info("Editor ready", "editor");
    let mut node = node("player", "Player", None, 0);
    node.components.insert(
        "SpriteRenderer2D".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    state.set_nodes(vec![node]);
    let snapshot = state.snapshot();

    let visible = visible_log_entries(
        &snapshot,
        LogOptions {
            show_info: false,
            show_warn: true,
            show_error: true,
            collapse_duplicates: false,
        },
    );

    assert_eq!(visible.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![1]);
    let row = log_row(visible[0].0, &visible[0].1, true);
    assert_eq!(row.index, 1);
    assert_eq!(row.level.as_str(), "Warn");
    assert_eq!(row.source.as_str(), "validation");
    assert!(row.detail.as_str().contains("SpriteRenderer2D"));
}

#[test]
fn debugger_rows_include_reload_state_policy_and_runtime_errors() {
    let mut snapshot = acacia_editor::state::EditorState::default().snapshot();
    snapshot.script_reload_state = ScriptReloadState::ReloadFailed;
    snapshot.script_change_policy = ScriptChangePolicy::StopPlayAndReload;
    snapshot.console_entries = vec![
        ConsoleEntry::error("play step failed\nstack: Update", "play"),
        ConsoleEntry::error("asset import failed", "import"),
    ];

    let rows = debugger_rows(&snapshot);
    assert_eq!(rows[0].section.as_str(), "Scripts");
    assert_eq!(rows[0].label.as_str(), "Reload state");
    assert_eq!(rows[0].value.as_str(), "Reload failed");
    assert_eq!(rows[0].severity.as_str(), "Error");
    assert_eq!(rows[1].value.as_str(), "Stop play and reload");
    assert!(rows.iter().any(|row| {
        row.section.as_str() == "Errors"
            && row.label.as_str() == "play"
            && row.value.as_str() == "play step failed"
    }));
    assert!(!rows.iter().any(|row| row.label.as_str() == "import"));
}

/// INVARIANT: the `Inspector` refresh hint must republish the asset-selection
/// strip (`set_asset_selection`), because the inspector header's path subtitle
/// reads `selected-asset-path` from it. An Inspector hint fires whenever the
/// inspector target changes — including the undo/redo of a `select_node`, which
/// emits `Inspector` (not `Assets`). Without this, undoing back to an asset
/// target leaves the header's path subtitle one refresh stale. The bridge
/// setters need a live window, so this asserts the wiring at the source level
/// (mirroring the popup-focus invariant tests in `main.rs`).
#[test]
fn inspector_hint_republishes_asset_selection_for_header_subtitle() {
    let src = include_str!("../sinks.rs");
    let hints_fn = src
        .find("pub fn sync_hints(")
        .expect("sync_hints must exist");
    let body = &src[hints_fn..];
    let arm = body
        .find("EditorRefreshHint::Inspector =>")
        .expect("sync_hints must have an Inspector hint arm");
    // The arm body runs up to the next hint arm; the asset-selection refresh
    // must live inside it so it shares the inspector's refresh pass.
    let arm_body_start = body[arm..]
        .find('{')
        .map(|i| arm + i)
        .expect("Inspector arm must have a body");
    let next_arm = body[arm_body_start..]
        .find("EditorRefreshHint::")
        .map(|i| arm_body_start + i)
        .unwrap_or(body.len());
    let arm_body = &body[arm_body_start..next_arm];
    assert!(
        arm_body.contains("set_asset_selection("),
        "the Inspector refresh-hint arm must call set_asset_selection so the \
             header's selected-asset-path subtitle refreshes in the same pass as \
             the selection restore"
    );
}

/// INVARIANT (finding N4): once a mutating command clears the selection, the
/// viewport caption must agree with the "No selection" the inspector's own
/// status text shows the same instant. It must NOT fall back to
/// `viewport_status` -- a one-shot per-command message ("Deleted node: X",
/// "World saved.", ...) that a fresh `EditorState` already carries by default
/// ("No world loaded.") with no selection, which is exactly the shape that
/// used to leak through and disagree with the other status region.
#[test]
fn world_viewport_context_reports_no_selection_not_a_stale_status_message() {
    let snapshot = acacia_editor::state::EditorState::default().snapshot();
    assert!(snapshot.selected_node_ids.is_empty());
    assert!(snapshot.selected_node_name.is_empty());
    assert!(
        !snapshot.viewport_status.is_empty(),
        "the default state's transient status message must be non-empty for \
             this test to actually exercise the old stale-fallback bug"
    );

    let (_, detail, _, _) = world_viewport_context(&snapshot);

    assert_eq!(detail, "No selection");
}
