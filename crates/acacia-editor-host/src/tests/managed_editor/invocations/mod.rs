use super::*;

#[test]
fn runtime_window_ownership_preserves_other_providers_and_rejects_conflicts_atomically() {
    let window = |id: &str| super::super::EditorWindowDeclaration {
        id: id.into(),
        title: id.into(),
        category: "Test".into(),
        default_dock_area: "Right".into(),
        instances: Default::default(),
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
    assert!(routes
        .register_windows(&[window("new"), window("rust")], ExtensionProvider::CoreClr)
        .is_err());
    assert_eq!(routes, before);
    assert!(routes
        .register_windows(
            &[window("another"), window("managed")],
            ExtensionProvider::Rust
        )
        .is_err());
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
fn only_managed_component_editors_run_their_hooks() {
    let editors = |component_type: &str, provider| {
        LoadedEditorDeclarations::from_provider(
            ManagedEditorDeclarations {
                component_editors: vec![super::super::ComponentEditorDeclaration {
                    component_type: component_type.into(),
                    editor_type: format!("{component_type}.Editor"),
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
            .managed_component_editors()
            .collect::<Vec<_>>(),
        ["managed"]
    );
}
