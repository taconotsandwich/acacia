use super::*;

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
