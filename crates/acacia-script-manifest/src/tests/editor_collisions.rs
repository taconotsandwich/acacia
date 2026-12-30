use super::*;
use serde_json::json;

fn editor(component: &str, editor_type: &str, level: DeclarationLevel) -> ComponentEditorDeclaration {
    ComponentEditorDeclaration {
        component_type: component.to_string(),
        editor_type: editor_type.to_string(),
        level,
        supports_multi_edit: false,
    }
}

fn editor_document(component: &str, editor_type: &str, level: DeclarationLevel) -> ManagedEditorDeclarations {
    ManagedEditorDeclarations {
        component_editors: vec![editor(component, editor_type, level)],
        ..ManagedEditorDeclarations::default()
    }
}

fn drawer_document(attribute: &str, drawer_type: &str, level: DeclarationLevel) -> ManagedEditorDeclarations {
    ManagedEditorDeclarations {
        field_drawers: vec![FieldDrawerDeclaration {
            attribute: attribute.to_string(),
            drawer_type: drawer_type.to_string(),
            level,
            supports_multi_edit: false,
        }],
        ..ManagedEditorDeclarations::default()
    }
}

#[test]
fn a_higher_level_editor_or_drawer_replaces_a_lower_one_in_either_order() {
    use DeclarationLevel::{Engine, Package, Project};
    for (lower, higher) in [(Engine, Package), (Package, Project), (Engine, Project)] {
        for higher_first in [false, true] {
            let low = editor_document("game.Turret", "LowEditor", lower);
            let high = editor_document("game.Turret", "HighEditor", higher);
            let (mut composed, next) = if higher_first { (high, low) } else { (low, high) };
            composed.append(next, "first", "second").unwrap();
            assert_eq!(
                composed.component_editors,
                [editor("game.Turret", "HighEditor", higher)],
                "{lower:?} under {higher:?}, higher first: {higher_first}"
            );

            let low = drawer_document("game.Range", "LowDrawer", lower);
            let high = drawer_document("game.Range", "HighDrawer", higher);
            let (mut composed, next) = if higher_first { (high, low) } else { (low, high) };
            composed.append(next, "first", "second").unwrap();
            assert_eq!(composed.field_drawers.len(), 1);
            assert_eq!(composed.field_drawers[0].drawer_type, "HighDrawer");
        }
    }
}

#[test]
fn levels_travel_in_the_document_as_camel_case_names() {
    let document =
        parse_declarations(r#"{"fieldDrawers":[{"attribute":"game.Range","drawerType":"Drawer","level":"package"}]}"#)
            .unwrap();
    assert_eq!(document.field_drawers[0].level, DeclarationLevel::Package);
    assert!(parse_declarations(r#"{"fieldDrawers":[{"attribute":"game.Range","drawerType":"Drawer"}]}"#).is_err());
}

#[test]
fn multi_edit_support_travels_in_the_document_and_is_off_when_absent() {
    let editor =
        json!({"componentType": "game.Turret", "editorType": "Editor", "level": "project", "supportsMultiEdit": true});
    let drawer = json!({"attribute": "game.Range", "drawerType": "Drawer", "level": "project"});
    let document =
        parse_declarations(&json!({"componentEditors": [editor], "fieldDrawers": [drawer]}).to_string()).unwrap();
    assert!(document.component_editors[0].supports_multi_edit);
    assert!(!document.field_drawers[0].supports_multi_edit);
    let encoded = serde_json::to_value(&document).unwrap();
    assert_eq!(encoded["componentEditors"][0]["supportsMultiEdit"], true);
    assert_eq!(encoded["fieldDrawers"][0]["supportsMultiEdit"], false);
}

#[test]
fn asset_postprocessor_lists_survive_decoding_and_composition() {
    let mut left = parse_declarations(r#"{"assetPostprocessors":[{"typeName":"rules.First"}]}"#).unwrap();
    let right = parse_declarations(r#"{"assetPostprocessors":[{"typeName":"rules.Second"}]}"#).unwrap();
    left.append(right, "first plugin", "second plugin").unwrap();
    let names: Vec<_> = left
        .asset_postprocessors
        .iter()
        .map(|entry| entry.type_name.as_str())
        .collect();
    assert_eq!(names, ["rules.First", "rules.Second"]);
}

#[test]
fn composed_component_editor_conflict_at_one_level_names_both_producers_and_keeps_original() {
    let mut managed = editor_document("game.Turret", "Managed.TurretEditor", DeclarationLevel::Package);
    managed.loaded_plugin_assemblies = vec!["managed.dll".to_string()];
    let before = managed.clone();
    let rust = editor_document("game.Turret", "Rust.TurretEditor", DeclarationLevel::Package);

    let error = managed.append(rust, "managed plugin", "Rust plugin").unwrap_err();

    assert!(
        matches!(
            &error,
            DeclarationError::DuplicateIdentity {
                kind: "component editor",
                id,
                first_producer,
                second_producer,
            } if id == "game.Turret"
                && first_producer == "managed plugin"
                && second_producer == "Rust plugin"
        ),
        "{error}"
    );
    assert_eq!(managed, before);
}

#[test]
fn append_rejects_duplicates_inside_either_producer_before_mutating() {
    for duplicate_on_left in [false, true] {
        let mut left = editor_document("left.Component", "LeftEditor", DeclarationLevel::Engine);
        let mut right = editor_document("right.Component", "RightEditor", DeclarationLevel::Project);
        let (duplicate, owner) = if duplicate_on_left {
            (&mut left, "managed plugin")
        } else {
            (&mut right, "Rust plugin")
        };
        duplicate.component_editors.push(duplicate.component_editors[0].clone());
        let before = left.clone();

        let error = left.append(right, "managed plugin", "Rust plugin").unwrap_err();

        let expected_id = if duplicate_on_left {
            "left.Component"
        } else {
            "right.Component"
        };
        assert!(
            matches!(
                &error,
                DeclarationError::DuplicateIdentity {
                    kind: "component editor",
                    id,
                    first_producer,
                    second_producer,
                } if id == expected_id && first_producer == owner && second_producer == owner
            ),
            "{error}"
        );
        assert_eq!(left, before);
    }
}

#[test]
fn shared_validator_rejects_each_kind_of_duplicate_identity() {
    let cases = [
        (
            "windows",
            "window",
            json!({"id":"same","title":"Window","category":"Game","defaultDockArea":"Left"}),
        ),
        (
            "commands",
            "command",
            json!({"id":"same","displayName":"Command","category":"Game","description":""}),
        ),
        (
            "menuItems",
            "menu item",
            json!({"path":"same","commandId":"command","order":0}),
        ),
        (
            "shortcuts",
            "shortcut command",
            json!({"commandId":"same","shortcut":"Ctrl+T"}),
        ),
        (
            "nodeCreations",
            "node creation",
            json!({"id":"same","menuPath":"Create/Game","displayName":"Game","dimension":"general","iconId":"","order":0,"placement":"none"}),
        ),
        (
            "tools",
            "tool",
            json!({"id":"same","displayName":"Tool","icon":"assets/tool.png","order":0}),
        ),
        (
            "assetActions",
            "asset action",
            json!({"id":"same","menuPath":"Assets/Game","displayName":"Action","iconId":"","order":0}),
        ),
        (
            "assetPreviewProviders",
            "asset preview provider",
            json!({"id":"same","displayName":"Preview","order":0}),
        ),
        (
            "overlays",
            "overlay",
            json!({"id":"same","title":"Overlay","defaultDisplay":false}),
        ),
        (
            "componentEditors",
            "component editor",
            serde_json::to_value(editor("same", "Editor", DeclarationLevel::Project)).unwrap(),
        ),
        (
            "fieldDrawers",
            "field drawer",
            json!({"attribute":"same","drawerType":"Drawer","level":"project"}),
        ),
        ("buildProcessors", "build processor", json!({"typeName":"same"})),
        ("assetPostprocessors", "asset postprocessor", json!({"typeName":"same"})),
        (
            "settingsPages",
            "settings page",
            json!({"path":"same","scope":"project","keywords":[]}),
        ),
        ("graphSchemas", "graph schema", json!({"domain":"same"})),
    ];
    for (field, kind, declaration) in cases {
        let document = json!({field: [declaration.clone(), declaration]}).to_string();

        let error = parse_declarations(&document).unwrap_err();

        assert!(
            matches!(
                &error,
                DeclarationError::DuplicateIdentity {
                    kind: actual_kind,
                    id,
                    ..
                } if *actual_kind == kind && id == "same"
            ),
            "{field}: {error}"
        );
    }
}

#[test]
fn a_package_and_a_project_cannot_both_provide_one_graph_domain() {
    let schema = |domain: &str| ManagedEditorDeclarations {
        graph_schemas: vec![GraphSchemaDeclaration {
            domain: domain.to_string(),
        }],
        ..ManagedEditorDeclarations::default()
    };
    let mut package = schema("acacia.shader");
    let before = package.clone();

    let error = package
        .append(schema("acacia.shader"), "package editors", "Rust editor")
        .unwrap_err();

    assert!(
        matches!(
            &error,
            DeclarationError::DuplicateIdentity {
                kind: "graph schema",
                id,
                first_producer,
                second_producer,
            } if id == "acacia.shader"
                && first_producer == "package editors"
                && second_producer == "Rust editor"
        ),
        "{error}"
    );
    assert_eq!(package, before);
    package
        .append(schema("game.dialogue"), "package editors", "Rust editor")
        .unwrap();
    assert_eq!(package.graph_schemas.len(), 2);
}

#[test]
fn different_commands_cannot_claim_the_same_shortcut_chord() {
    let mut left = ManagedEditorDeclarations {
        shortcuts: vec![ShortcutDeclaration {
            command_id: "left.command".to_string(),
            shortcut: "Ctrl+T".to_string(),
            context: None,
        }],
        ..ManagedEditorDeclarations::default()
    };
    let right = ManagedEditorDeclarations {
        shortcuts: vec![ShortcutDeclaration {
            command_id: "right.command".to_string(),
            shortcut: "Ctrl+T".to_string(),
            context: None,
        }],
        ..ManagedEditorDeclarations::default()
    };

    let error = left.append(right, "managed plugin", "Rust plugin").unwrap_err();

    assert!(
        matches!(
            &error,
            DeclarationError::DuplicateIdentity {
                kind: "shortcut chord",
                id,
                first_producer,
                second_producer,
            } if id == "Ctrl+T"
                && first_producer == "managed plugin"
                && second_producer == "Rust plugin"
        ),
        "{error}"
    );
}

#[test]
fn command_references_and_ids_from_different_kinds_do_not_conflict() {
    let mut left = editor_document("game.command", "Editor", DeclarationLevel::Project);
    left.commands.push(CommandDeclaration {
        id: "game.command".to_string(),
        display_name: "Game".to_string(),
        category: "Game".to_string(),
        description: String::new(),
    });
    left.menu_items.push(MenuItemDeclaration {
        path: "Game/Command".to_string(),
        command_id: "game.command".to_string(),
        order: 0,
    });
    let right = ManagedEditorDeclarations {
        windows: vec![EditorWindowDeclaration {
            id: "game.command".to_string(),
            title: "Game".to_string(),
            category: "Game".to_string(),
            default_dock_area: "Left".to_string(),
            instances: Default::default(),
            opens: vec![],
        }],
        menu_items: vec![MenuItemDeclaration {
            path: "Tools/Command".to_string(),
            command_id: "game.command".to_string(),
            order: 0,
        }],
        shortcuts: vec![ShortcutDeclaration {
            command_id: "game.command".to_string(),
            shortcut: "Ctrl+G".to_string(),
            context: None,
        }],
        ..ManagedEditorDeclarations::default()
    };

    left.append(right, "managed plugin", "Rust plugin").unwrap();

    assert_eq!(left.menu_items.len(), 2);
    assert_eq!(left.component_editors.len(), 1);
    assert_eq!(left.windows.len(), 1);
    validate_declarations(&left).unwrap();
}

#[test]
fn successful_composition_deduplicates_loaded_assemblies() {
    let mut left = editor_document("left.Component", "Editor", DeclarationLevel::Engine);
    left.loaded_plugin_assemblies = vec!["shared.dll".to_string(), "managed.dll".to_string()];
    let mut right = editor_document("right.Component", "Editor", DeclarationLevel::Package);
    right.loaded_plugin_assemblies = vec!["rust.dll".to_string(), "shared.dll".to_string()];

    left.append(right, "managed plugin", "Rust plugin").unwrap();

    assert_eq!(left.component_editors.len(), 2);
    assert_eq!(left.loaded_plugin_assemblies, ["managed.dll", "rust.dll", "shared.dll"]);
}

#[test]
fn invalid_incoming_declaration_leaves_original_unchanged() {
    let mut left = editor_document("left.Component", "Editor", DeclarationLevel::Project);
    let before = left.clone();
    let right = ManagedEditorDeclarations {
        windows: vec![EditorWindowDeclaration {
            id: "window".to_string(),
            title: "Game".to_string(),
            category: "Game".to_string(),
            default_dock_area: "Unknown".to_string(),
            instances: Default::default(),
            opens: vec![],
        }],
        ..ManagedEditorDeclarations::default()
    };

    assert!(left.append(right, "managed plugin", "Rust plugin").is_err());
    assert_eq!(left, before);
}

#[test]
fn window_opens_parse_with_defaults_and_need_a_data_type_and_a_bare_extension() {
    let document = |opens: serde_json::Value| {
        parse_declarations(
            &json!({
                "windows": [{"id": "palette", "title": "Palette", "category": "Tools", "defaultDockArea": "Left", "opens": opens}]
            })
            .to_string(),
        )
    };
    assert_eq!(
        document(json!([{"dataType": "PaletteData", "extension": "acaciadata"}]))
            .unwrap()
            .windows[0]
            .opens,
        [EditorWindowOpens {
            data_type: "PaletteData".to_string(),
            extension: "acaciadata".to_string(),
            order: 0,
        }]
    );
    for (data_type, extension) in [
        ("", "acaciadata"),
        (" ", "acaciadata"),
        ("PaletteData", ""),
        ("PaletteData", ".acaciadata"),
        ("PaletteData", "a/b"),
    ] {
        let error = document(json!([{"dataType": data_type, "extension": extension}])).unwrap_err();
        assert!(matches!(error, DeclarationError::InvalidWindowOpens { .. }), "{error}");
    }
}

#[test]
fn gizmo_drawers_parse_append_in_order_and_need_a_component_and_a_state() {
    let document = parse_declarations(
        &json!({
            "gizmos": [
                {"component": "Game.Turret", "typeName": "Game.TurretGizmos", "method": "DrawRange", "selected": true, "notSelected": true},
                {"component": "Game.Turret", "typeName": "Game.TurretGizmos", "method": "DrawAim", "selected": true, "notSelected": false}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let mut left = document.clone();
    left.append(document, "managed plugin", "Rust plugin").unwrap();
    let methods: Vec<&str> = left.gizmos.iter().map(|gizmo| gizmo.method.as_str()).collect();
    assert_eq!(methods, ["DrawRange", "DrawAim", "DrawRange", "DrawAim"]);

    for (component, selected, not_selected) in [("", true, false), ("Game.Turret", false, false)] {
        let invalid = ManagedEditorDeclarations {
            gizmos: vec![GizmoDrawerDeclaration {
                component: component.to_string(),
                type_name: "Game.TurretGizmos".to_string(),
                method: "Draw".to_string(),
                selected,
                not_selected,
            }],
            ..ManagedEditorDeclarations::default()
        };
        let error = validate_declarations(&invalid).unwrap_err();
        assert!(
            matches!(
                &error,
                DeclarationError::UnsupportedGizmoDrawer { type_name, method }
                    if type_name == "Game.TurretGizmos" && method == "Draw"
            ),
            "{error}"
        );
    }
}

#[test]
fn settings_page_scope_must_be_project_or_user() {
    for (scope, accepted) in [("project", true), ("user", true), ("player", false)] {
        let document =
            json!({"settingsPages": [{"path":"Project/Acme","scope":scope,"keywords":["acme"]}]}).to_string();

        let result = parse_declarations(&document);

        assert_eq!(result.is_ok(), accepted, "{scope}: {result:?}");
        if let Err(error) = result {
            assert!(
                matches!(
                    &error,
                    DeclarationError::UnsupportedSettingsScope { path, scope }
                        if path == "Project/Acme" && scope == "player"
                ),
                "{error}"
            );
        }
    }
}

#[test]
fn a_route_declares_a_known_scope_and_kind_under_a_route_name() {
    let name = "Fixture.Editor.Session.Echo";
    for (name, scope, kind, accepted) in [
        (name, "launcher", "query", true),
        (name, "project", "mutation", true),
        (name, "session", "query", true),
        (name, "window", "mutation", true),
        (name, "Session", "query", false),
        (name, "session", "command", false),
        ("Fixture Echo", "session", "query", false),
    ] {
        let document = json!({"routes":[
            {"name":name,"description":"","scope":scope,"kind":kind,"agent":false}
        ]})
        .to_string();

        let result = parse_declarations(&document);

        assert_eq!(result.is_ok(), accepted, "{name}, {scope}, {kind}: {result:?}");
        if let Err(error) = result {
            assert!(
                matches!(&error, DeclarationError::InvalidRoute { name: refused } if refused == name),
                "{error}"
            );
        }
    }
}

#[test]
fn tool_icon_must_be_a_project_or_package_asset_path() {
    let tool =
        |icon: &str| json!({"tools":[{"id":"game.paint","displayName":"Paint","icon":icon,"order":0}]}).to_string();
    for icon in ["assets/icons/paint.png", "package://acacia-audio/icons/mixer.png"] {
        let declarations = parse_declarations(&tool(icon)).unwrap();
        assert_eq!(declarations.tools[0].icon, icon);
    }

    for icon in [
        "",
        "move",
        "Assets/Icons/Paint.png",
        "assets\\icons\\paint.png",
        "assets/../paint.png",
        " assets/paint.png",
        "package://",
        "package://acacia-audio",
        "package://Acacia/mixer.png",
        "package:///mixer.png",
        "package://acacia-audio/../mixer.png",
        "package://acacia-audio/icons//mixer.png",
    ] {
        let error = parse_declarations(&tool(icon)).unwrap_err();

        assert!(
            matches!(
                &error,
                DeclarationError::UnsupportedToolIcon {
                    id,
                    icon: actual_icon,
                    ..
                } if id == "game.paint" && actual_icon == icon
            ),
            "{icon:?}: {error}"
        );
    }
}

#[test]
fn builtin_tool_icon_requires_engine_origin() {
    for (engine, icon, accepted) in [
        (true, "builtin:shape-edit", true),
        (false, "builtin:shape-edit", false),
        (true, "builtin:", false),
        (true, "builtin:../shape", false),
        (true, "builtin:shape edit", false),
        (true, "assets/icons/shape.png", true),
    ] {
        let document = json!({"tools":[{
            "id":"acacia.shape", "displayName":"Shape", "icon":icon, "order":0, "engine":engine
        }]})
        .to_string();
        assert_eq!(parse_declarations(&document).is_ok(), accepted, "{document}");
    }
}

#[test]
fn node_creation_placement_must_be_valid_and_match_dimension() {
    for (dimension, placement, accepted) in [
        ("general", "none", true),
        ("2d", "none", true),
        ("2d", "transform2d", true),
        ("3d", "none", true),
        ("3d", "transform3d", true),
        ("general", "transform2d", false),
        ("general", "transform3d", false),
        ("2d", "transform3d", false),
        ("3d", "transform2d", false),
        ("3d", "child", false),
        ("general", "", false),
    ] {
        let document = json!({"nodeCreations":[{
            "id":"game.create",
            "menuPath":"Create/Game",
            "displayName":"Game",
            "dimension":dimension,
            "iconId":"",
            "order":0,
            "placement":placement
        }]})
        .to_string();
        assert_eq!(
            parse_declarations(&document).is_ok(),
            accepted,
            "dimension={dimension} placement={placement}"
        );
    }
}

#[test]
fn asset_actions_and_preview_providers_validate_extensions_with_optional_leading_dot() {
    for (extension, accepted) in [
        (".png", true),
        ("png", true),
        (".CSV", true),
        ("tsv-1_2", true),
        ("", false),
        (".", false),
        ("..png", false),
        (".tar.gz", false),
        ("tar.gz", false),
        (" .png", false),
        ("png ", false),
    ] {
        let action_doc = json!({"assetActions":[{
            "id":"game.act",
            "menuPath":"Assets/Act",
            "displayName":"Act",
            "extensions":[extension],
            "iconId":"document",
            "order":0
        }]})
        .to_string();
        assert_eq!(
            parse_declarations(&action_doc).is_ok(),
            accepted,
            "action extension={extension:?}"
        );

        let preview_doc = json!({"assetPreviewProviders":[{
            "id":"game.preview",
            "displayName":"Preview",
            "extensions":[extension],
            "dataTypes":[],
            "order":0
        }]})
        .to_string();
        assert_eq!(
            parse_declarations(&preview_doc).is_ok(),
            accepted,
            "preview extension={extension:?}"
        );
    }
}

#[test]
fn plugin_tools_cannot_redeclare_builtin_tool_ids() {
    for id in ["select", "move", "rotate", "scale", "universal", "rect"] {
        let document = json!({"tools":[{
            "id": id,
            "displayName": "Custom",
            "icon": "assets/icons/custom.png",
            "order": 0
        }]})
        .to_string();
        let error = parse_declarations(&document).unwrap_err();
        assert!(
            matches!(&error, DeclarationError::BuiltinToolId { id: actual } if actual == id),
            "{id}: {error}"
        );
    }
    for id in ["Select", "universal.custom", "rect-tool"] {
        let document = json!({"tools":[{
            "id": id,
            "displayName": "Custom",
            "icon": "assets/icons/custom.png",
            "order": 0
        }]})
        .to_string();
        parse_declarations(&document).unwrap_or_else(|error| panic!("{id} should be accepted: {error}"));
    }
}

#[test]
fn csharp_builtin_tool_ids_match_rust_definition() {
    let cs_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dotnet/Acacia/Shared/EditorDeclarationValidation.cs");
    let source = std::fs::read_to_string(&cs_path).unwrap();
    let line = source
        .lines()
        .find(|line| line.contains("BuiltinToolIds"))
        .expect("EditorDeclarationValidation.cs must declare BuiltinToolIds");
    let start = line.find('{').expect("BuiltinToolIds initializer start");
    let end = line.rfind('}').expect("BuiltinToolIds initializer end");
    let cs_ids: Vec<&str> = line[start + 1..end]
        .split(',')
        .map(|part| part.trim().trim_matches('"'))
        .filter(|part| !part.is_empty())
        .collect();
    assert_eq!(cs_ids, EDITOR_BUILTIN_TOOL_IDS);
}
