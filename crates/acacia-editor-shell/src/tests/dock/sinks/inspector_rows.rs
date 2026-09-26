use super::*;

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
                field(
                    "default_renderer",
                    "Default Renderer",
                    SettingsFieldType::AssetRef {
                        asset_type: Some("AcaciaRendererAsset3D".to_string()),
                    },
                ),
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
    assert_eq!(
        key_of("physics/default_renderer").editor_kind.as_str(),
        "asset"
    );
    assert_eq!(
        key_of("physics/default_renderer").asset_type.as_str(),
        "AcaciaRendererAsset3D"
    );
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
    use acacia_node::TransformData2D;

    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Sprite", None, 0).with_transform_2d(
        TransformData2D {
            metadata: Default::default(),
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
fn reference_type_row_keeps_display_names_and_type_ids_in_exact_parallel_models() {
    let mut field = ref_field("reference-type", "Game.EnemyTarget");
    field.enum_variants = vec!["None".to_string(), "Game.EnemyTarget".to_string()];
    field.option_values = vec!["0".to_string(), "12751021375793990662".to_string()];
    let row = inspector_row(&field, &options(&[], &[]));

    assert_eq!(row.editor_kind.as_str(), "reference-type");
    assert_eq!(row.selected_index, 1);
    assert_eq!(row.variants.row_data(0).unwrap().as_str(), "None");
    assert_eq!(
        row.variants.row_data(1).unwrap().as_str(),
        "Game.EnemyTarget"
    );
    assert_eq!(row.option_values.row_data(0).unwrap().as_str(), "0");
    assert_eq!(
        row.option_values.row_data(1).unwrap().as_str(),
        "12751021375793990662"
    );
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
fn importer_setting_keeps_its_catalog_widget_when_value_matches_an_asset_id() {
    let asset_id = "3f10e70b-c67c-44d3-8f8d-a4a4ae6c3358";
    let assets = vec![AssetEntry::new(
        asset_id,
        "Matching Asset",
        "acacia.image.texture",
        "assets/matching.png",
    )];
    let mut field = InspectorField::new("Import", "Label", asset_id);
    field.editable = true;
    field.field_key = "/label".to_string();
    field.editor_kind = "text".to_string();

    let row = inspector_row(&field, &options(&assets, &[]));

    assert_eq!(row.editor_kind.as_str(), "text");
    assert_eq!(row.value.as_str(), asset_id);
    assert_eq!(row.raw_value.as_str(), "");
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
        AssetEntry::new("asset-1", "Hero", "acacia.image.texture", "art/hero.png")
            .with_labels(vec!["enemy".to_string(), "boss".to_string()]),
        AssetEntry::new("asset-2", "Brick", "acacia.image.texture", "art/brick.png"),
    ]);
    state.select_asset("asset-1");
    let snapshot = state.snapshot();

    let fields = selected_asset_fields(&snapshot);
    assert_eq!(fields.name, "Hero");
    assert_eq!(fields.kind, "acacia.image.texture");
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
        "acacia.image.texture",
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
