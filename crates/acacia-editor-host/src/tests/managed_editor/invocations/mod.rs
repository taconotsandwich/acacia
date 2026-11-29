use super::*;
use acacia_script_manifest::editor::DeclarationLevel;

fn levelled(
    component_type: &str,
    level: DeclarationLevel,
    provider: ExtensionProvider,
) -> LoadedEditorDeclarations {
    LoadedEditorDeclarations::from_provider(
        ManagedEditorDeclarations {
            component_editors: vec![super::super::ComponentEditorDeclaration {
                component_type: component_type.into(),
                editor_type: format!("{provider:?}.Editor"),
                level,
            }],
            field_drawers: vec![super::super::FieldDrawerDeclaration {
                attribute: component_type.into(),
                drawer_type: format!("{provider:?}.Drawer"),
                level,
            }],
            ..Default::default()
        },
        provider,
    )
}

#[test]
fn the_higher_level_routes_a_component_editor_and_drawer_in_either_order() {
    use DeclarationLevel::{Engine, Package, Project};
    use ExtensionProvider::{CoreClr, Linked, Rust};
    for (low, high) in [
        ((Engine, CoreClr), (Package, Linked)),
        ((Package, Linked), (Project, Rust)),
        ((Package, CoreClr), (Project, Rust)),
    ] {
        for high_first in [false, true] {
            let (first, second) = if high_first { (high, low) } else { (low, high) };
            let mut loaded = levelled("game.Turret", first.0, first.1);
            loaded
                .append(
                    levelled("game.Turret", second.0, second.1),
                    "first",
                    "second",
                )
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
    let mut loaded = levelled(
        "game.Turret",
        DeclarationLevel::Package,
        ExtensionProvider::CoreClr,
    );
    let error = loaded
        .append(
            levelled(
                "game.Turret",
                DeclarationLevel::Package,
                ExtensionProvider::Linked,
            ),
            "managed editor",
            "package editors",
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("game.Turret"), "{error}");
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
        ExtensionProvider::Rust,
    )
    .invocations;
    routes
        .register_windows(&[window("rust.runtime")], ExtensionProvider::Rust)
        .unwrap();
    assert!(!routes.uses_coreclr());
    assert_eq!(routes.window("rust.runtime"), Ok(ExtensionProvider::Rust));
    routes
        .register_windows(&[window("managed")], ExtensionProvider::CoreClr)
        .unwrap();
    assert!(routes.uses_coreclr());
    assert_eq!(routes.window("managed"), Ok(ExtensionProvider::CoreClr));
    assert_eq!(routes.window("rust"), Ok(ExtensionProvider::Rust));
    let before = routes.clone();
    assert!(
        routes
            .register_windows(&[window("new"), window("rust")], ExtensionProvider::CoreClr)
            .is_err()
    );
    assert_eq!(routes, before);
    assert!(
        routes
            .register_windows(
                &[window("another"), window("managed")],
                ExtensionProvider::Rust
            )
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
            declarations("rust", ExtensionProvider::Rust),
            "managed editor",
            "Rust editor",
        )
        .unwrap();
    assert_eq!(
        loaded.invocations.command("managed"),
        Ok(ExtensionProvider::CoreClr)
    );
    assert_eq!(
        loaded.invocations.command("rust"),
        Ok(ExtensionProvider::Rust)
    );
    assert!(loaded.invocations.command("absent").is_err());
}

#[test]
fn conflicting_providers_cannot_dispatch_by_load_order() {
    for (first, second) in [
        (ExtensionProvider::CoreClr, ExtensionProvider::Rust),
        (ExtensionProvider::Rust, ExtensionProvider::CoreClr),
    ] {
        let mut loaded = declarations("shared", first);
        let error = loaded
            .append(declarations("shared", second), "first", "second")
            .unwrap_err()
            .to_string();
        assert!(error.contains("'first' and 'second'"), "{error}");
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
        (ExtensionProvider::Rust, ExtensionProvider::CoreClr),
        (ExtensionProvider::CoreClr, ExtensionProvider::Rust),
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
        assert_eq!(
            loaded.invocations.settings_page("Project/Shared"),
            Ok(first)
        );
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
                }],
                ..Default::default()
            },
            provider,
        )
    };
    let mut loaded = editors("managed", ExtensionProvider::CoreClr);
    loaded
        .append(
            editors("rust", ExtensionProvider::Rust),
            "managed editor",
            "Rust editor",
        )
        .unwrap();
    assert_eq!(
        loaded
            .invocations
            .component_editors(&[])
            .collect::<Vec<_>>(),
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
                }],
                ..Default::default()
            },
            provider,
        )
    };
    let mut loaded = drawers("managed", ExtensionProvider::CoreClr);
    loaded
        .append(
            drawers("rust", ExtensionProvider::Rust),
            "managed editor",
            "Rust editor",
        )
        .unwrap();
    assert_eq!(
        loaded.invocations.field_drawers(&[]).collect::<Vec<_>>(),
        ["managed"]
    );
    let mut session = acacia_editor::session::EditorSession::from_state(
        acacia_editor::state::EditorState::default(),
    );
    crate::managed_editor::apply_startup_component_editors(&mut session, &loaded, &[]);
    assert_eq!(session.field_drawers(), ["managed"]);
    crate::managed_editor::apply_startup_component_editors(
        &mut session,
        &LoadedEditorDeclarations::default(),
        &[],
    );
    assert!(session.field_drawers().is_empty());
}
