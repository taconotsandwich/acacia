use super::*;
use acacia_script_manifest::editor::DeclarationLevel;

fn levelled(component_type: &str, level: DeclarationLevel, provider: ExtensionProvider) -> LoadedEditorDeclarations {
    LoadedEditorDeclarations::from_provider(
        ManagedEditorDeclarations {
            component_editors: vec![super::super::ComponentEditorDeclaration {
                component_type: component_type.into(),
                editor_type: format!("{provider:?}.Editor"),
                level,
                supports_multi_edit: false,
            }],
            field_drawers: vec![super::super::FieldDrawerDeclaration {
                attribute: component_type.into(),
                drawer_type: format!("{provider:?}.Drawer"),
                level,
                supports_multi_edit: false,
            }],
            ..Default::default()
        },
        provider,
    )
}

#[test]
fn the_higher_level_routes_a_component_editor_and_drawer_in_either_order() {
    use DeclarationLevel::{Engine, Package, Project};
    use ExtensionProvider::{CoreClr, Linked};
    for (low, high) in [
        ((Engine, CoreClr), (Package, Linked)),
        ((Package, Linked), (Project, CoreClr)),
        ((Package, CoreClr), (Project, Linked)),
    ] {
        for high_first in [false, true] {
            let (first, second) = if high_first { (high, low) } else { (low, high) };
            let mut loaded = levelled("game.Turret", first.0, first.1);
            loaded
                .append(levelled("game.Turret", second.0, second.1), "first", "second")
                .unwrap();
            let invocations = &loaded.invocations;
            assert_eq!(invocations.component_editor("game.Turret"), Ok(high.1));
            assert_eq!(invocations.field_drawer("game.Turret"), Ok(high.1));
            assert_eq!(
                loaded.document.component_editors[0].editor_type,
                format!("{:?}.Editor", high.1)
            );
        }
    }
}

#[test]
fn one_component_editor_target_at_one_level_in_two_providers_is_refused() {
    let mut loaded = levelled("game.Turret", DeclarationLevel::Package, ExtensionProvider::CoreClr);
    let error = loaded
        .append(
            levelled("game.Turret", DeclarationLevel::Package, ExtensionProvider::Linked),
            "managed editor",
            "package editors",
        )
        .unwrap_err();
    assert!(
        matches!(
            &error,
            acacia_script_manifest::editor::DeclarationError::DuplicateIdentity {
                kind: "component editor",
                id,
                first_producer,
                second_producer,
            } if id == "game.Turret" && first_producer == "managed editor" && second_producer == "package editors"
        ),
        "{error}"
    );
    assert_eq!(
        loaded.invocations.component_editor("game.Turret"),
        Ok(ExtensionProvider::CoreClr)
    );
}

#[test]
fn runtime_window_ownership_preserves_other_providers_and_rejects_conflicts_atomically() {
    let window = |id: &str| super::super::EditorWindowDeclaration {
        id: id.into(),
        title: id.into(),
        category: "Test".into(),
        default_dock_area: "Right".into(),
        instances: Default::default(),
        opens: vec![],
    };
    let mut routes = LoadedEditorDeclarations::from_provider(
        ManagedEditorDeclarations {
            windows: vec![window("rust")],
            ..Default::default()
        },
        ExtensionProvider::Linked,
    )
    .invocations;
    routes
        .register_windows(&[window("rust.runtime")], ExtensionProvider::Linked)
        .unwrap();
    assert!(!routes.uses_coreclr());
    assert_eq!(routes.window("rust.runtime"), Ok(ExtensionProvider::Linked));
    routes
        .register_windows(&[window("managed")], ExtensionProvider::CoreClr)
        .unwrap();
    assert!(routes.uses_coreclr());
    assert_eq!(routes.window("managed"), Ok(ExtensionProvider::CoreClr));
    assert_eq!(routes.window("rust"), Ok(ExtensionProvider::Linked));
    let before = routes.clone();
    assert!(
        routes
            .register_windows(&[window("new"), window("rust")], ExtensionProvider::CoreClr)
            .is_err()
    );
    assert_eq!(routes, before);
    assert!(
        routes
            .register_windows(&[window("another"), window("managed")], ExtensionProvider::Linked)
            .is_err()
    );
    assert_eq!(routes, before);
}

fn declarations(id: &str, provider: ExtensionProvider) -> LoadedEditorDeclarations {
    LoadedEditorDeclarations::from_provider(
        ManagedEditorDeclarations {
            commands: vec![super::super::CommandDeclaration {
                id: id.into(),
                display_name: id.into(),
                category: "Test".into(),
                description: String::new(),
            }],
            ..Default::default()
        },
        provider,
    )
}

#[test]
fn merged_declarations_retain_their_invocation_provider() {
    let mut loaded = declarations("managed", ExtensionProvider::CoreClr);
    loaded
        .append(
            declarations("rust", ExtensionProvider::Linked),
            "managed editor",
            "Rust editor",
        )
        .unwrap();
    assert_eq!(loaded.invocations.command("managed"), Ok(ExtensionProvider::CoreClr));
    assert_eq!(loaded.invocations.command("rust"), Ok(ExtensionProvider::Linked));
    assert!(loaded.invocations.command("absent").is_err());
}

#[test]
fn conflicting_providers_cannot_dispatch_by_load_order() {
    for (first, second) in [
        (ExtensionProvider::CoreClr, ExtensionProvider::Linked),
        (ExtensionProvider::Linked, ExtensionProvider::CoreClr),
    ] {
        let mut loaded = declarations("shared", first);
        let error = loaded
            .append(declarations("shared", second), "first", "second")
            .unwrap_err();
        assert!(
            matches!(
                &error,
                acacia_script_manifest::editor::DeclarationError::DuplicateIdentity {
                    kind: "command",
                    id,
                    first_producer,
                    second_producer,
                } if id == "shared" && first_producer == "first" && second_producer == "second"
            ),
            "{error}"
        );
        assert_eq!(loaded.invocations.command("shared"), Ok(first));
    }
}

#[test]
fn duplicate_settings_paths_keep_the_first_in_one_provider_and_reject_cross_provider_conflicts() {
    let page = || super::super::EditorSettingsPageDeclaration {
        path: "Project/Shared".into(),
        scope: "project".into(),
        keywords: vec![],
    };
    for (first, second) in [
        (ExtensionProvider::Linked, ExtensionProvider::CoreClr),
        (ExtensionProvider::CoreClr, ExtensionProvider::Linked),
    ] {
        let document = || ManagedEditorDeclarations {
            settings_pages: vec![page()],
            ..Default::default()
        };
        let mut duplicated = document();
        duplicated.settings_pages.push(page());
        let mut loaded = LoadedEditorDeclarations::from_provider(duplicated, first);
        assert!(
            loaded
                .append(
                    LoadedEditorDeclarations::from_provider(document(), second),
                    "first",
                    "second"
                )
                .is_err()
        );
        assert_eq!(loaded.invocations.settings_page("Project/Shared"), Ok(first));
    }
}

#[test]
fn only_managed_component_editors_run_their_hooks() {
    let editors = |component_type: &str, provider| {
        LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                component_editors: vec![super::super::ComponentEditorDeclaration {
                    component_type: component_type.into(),
                    editor_type: format!("{component_type}.Editor"),
                    level: DeclarationLevel::Project,
                    supports_multi_edit: false,
                }],
                ..Default::default()
            },
            provider,
        )
    };
    let mut loaded = editors("managed", ExtensionProvider::CoreClr);
    loaded
        .append(
            editors("rust", ExtensionProvider::Linked),
            "managed editor",
            "Rust editor",
        )
        .unwrap();
    assert_eq!(
        loaded.invocations.component_editors(&[]).collect::<Vec<_>>(),
        ["managed"]
    );
}

#[test]
fn only_managed_field_drawers_draw() {
    crate::initialize_editor_registry();
    let drawers = |attribute: &str, provider| {
        LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                field_drawers: vec![super::super::FieldDrawerDeclaration {
                    attribute: attribute.into(),
                    drawer_type: format!("{attribute}.Drawer"),
                    level: DeclarationLevel::Project,
                    supports_multi_edit: false,
                }],
                ..Default::default()
            },
            provider,
        )
    };
    let mut loaded = drawers("managed", ExtensionProvider::CoreClr);
    loaded
        .append(
            drawers("rust", ExtensionProvider::Linked),
            "managed editor",
            "Rust editor",
        )
        .unwrap();
    assert_eq!(loaded.invocations.field_drawers(&[]).collect::<Vec<_>>(), ["managed"]);
    let mut session = acacia_editor::session::EditorSession::from_state(acacia_editor::state::EditorState::default());
    crate::managed_editor::apply_startup_component_editors(&mut session, &loaded, &[]);
    assert_eq!(session.field_drawers(), ["managed"]);
    crate::managed_editor::apply_startup_component_editors(&mut session, &LoadedEditorDeclarations::default(), &[]);
    assert!(session.field_drawers().is_empty());
}

/// The session learns from each chosen declaration whether its editor or
/// drawer supports multi-edit: while several nodes are selected only those
/// get sections, on every selected node.
#[test]
fn startup_component_editors_carry_each_declarations_multi_edit_support() {
    use acacia_editor::state::{EditorState, Node, NodeDimension, ScriptBehaviorEntry};
    crate::initialize_editor_registry();
    const MULTI: &str = "script://GameAssembly/Game.MultiAttribute";
    const SINGLE: &str = "script://GameAssembly/Game.SingleAttribute";
    let attributed = |name: &str, attribute: &str| {
        let mut field = acacia_api_desc::FieldDescriptor::new(name, acacia_api_desc::FieldType::F32);
        field.attributes.push(acacia_api_desc::FieldAttribute {
            name: attribute.into(),
            arguments: serde_json::Value::Null,
        });
        field
    };
    let script = |name: &str, type_id, fields: Vec<acacia_api_desc::FieldDescriptor>| {
        let mut behavior =
            ScriptBehaviorEntry::managed(format!("Game.{name}"), name, type_id, 0, NodeDimension::General).unwrap();
        behavior.descriptor.fields = fields;
        behavior
    };
    let mut state = EditorState::default();
    let drawn = vec![attributed("Range", MULTI), attributed("Speed", SINGLE)];
    state.set_script_behavior_manifest(
        vec![
            script("Multi", 1, vec![]),
            script("Single", 2, vec![]),
            script("Drawn", 3, drawn),
        ],
        None,
    );
    let nodes = [("a", "A"), ("b", "B")].map(|(id, name)| {
        let mut node = Node::new(id, name);
        for script in ["Game.Multi", "Game.Single", "Game.Drawn"] {
            let table = acacia_binary::Value::Table(acacia_binary::Table::new());
            node.scripts.insert(script.to_string(), table);
        }
        node
    });
    state.set_nodes(nodes.to_vec());
    state.select_nodes(&["a".to_string(), "b".to_string()]);
    let mut session = acacia_editor::session::EditorSession::from_state(state);
    let editor = |name: &str, supports_multi_edit| super::super::ComponentEditorDeclaration {
        component_type: format!("script://GameAssembly/Game.{name}"),
        editor_type: format!("Game.{name}Editor"),
        level: DeclarationLevel::Project,
        supports_multi_edit,
    };
    let drawer = |attribute: &str, supports_multi_edit| super::super::FieldDrawerDeclaration {
        attribute: attribute.into(),
        drawer_type: format!("{attribute}.Drawer"),
        level: DeclarationLevel::Project,
        supports_multi_edit,
    };
    let loaded = LoadedEditorDeclarations::from_provider(
        ManagedEditorDeclarations {
            component_editors: vec![editor("Multi", true), editor("Single", false)],
            field_drawers: vec![drawer(MULTI, true), drawer(SINGLE, false)],
            ..Default::default()
        },
        ExtensionProvider::CoreClr,
    );
    crate::managed_editor::apply_startup_component_editors(&mut session, &loaded, &[]);

    let mut sections: Vec<_> = session
        .component_editor_sections()
        .into_iter()
        .map(|section| {
            (
                section.component_type,
                section.field.map(|field| field.path),
                section.node_ids,
            )
        })
        .collect();
    sections.sort();
    let both = vec!["a".to_string(), "b".to_string()];
    assert_eq!(
        sections,
        [
            (
                "script://GameAssembly/Game.Drawn".to_string(),
                Some("Range".to_string()),
                both.clone()
            ),
            ("script://GameAssembly/Game.Multi".to_string(), None, both),
        ]
    );
}

#[test]
fn graph_extension_invocations_route_by_provider_and_reject_cross_provider_duplicates() {
    let graph_decls = |domain: &str, provider| {
        LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                graph_schemas: vec![super::super::GraphSchemaDeclaration { domain: domain.into() }],
                graph_live_adapters: vec![super::super::GraphLiveAdapterDeclaration { domain: domain.into() }],
                graph_node_preview_providers: vec![super::super::GraphNodePreviewProviderDeclaration {
                    domain: domain.into(),
                }],
                ..Default::default()
            },
            provider,
        )
    };
    let mut loaded = graph_decls("managed.graph", ExtensionProvider::CoreClr);
    loaded
        .append(
            graph_decls("rust.graph", ExtensionProvider::Linked),
            "managed editor",
            "Rust editor",
        )
        .unwrap();

    assert_eq!(
        loaded.invocations.graph_schemas(&[]).collect::<Vec<_>>(),
        [("managed.graph", ExtensionProvider::CoreClr)]
    );
    assert_eq!(
        loaded
            .invocations
            .graph_live_adapters(&[ExtensionProvider::Linked])
            .collect::<Vec<_>>(),
        [
            ("managed.graph", ExtensionProvider::CoreClr),
            ("rust.graph", ExtensionProvider::Linked),
        ]
    );
    assert_eq!(
        loaded
            .invocations
            .graph_node_preview_providers(&[ExtensionProvider::Linked])
            .collect::<Vec<_>>(),
        [
            ("managed.graph", ExtensionProvider::CoreClr),
            ("rust.graph", ExtensionProvider::Linked),
        ]
    );

    let duplicate = loaded
        .append(
            graph_decls("managed.graph", ExtensionProvider::Linked),
            "composed",
            "linked",
        )
        .unwrap_err();
    assert!(
        matches!(
            duplicate,
            acacia_script_manifest::editor::DeclarationError::DuplicateIdentity { .. }
        ),
        "{duplicate}"
    );
}
