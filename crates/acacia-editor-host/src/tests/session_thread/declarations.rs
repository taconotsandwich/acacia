use crate::managed_editor::{
    ComponentEditorDeclaration, ExtensionProvider, LoadedEditorDeclarations,
    ManagedEditorDeclarations, apply_startup_component_editors,
};

use super::*;

fn managed_editors(component_types: &[&str]) -> LoadedEditorDeclarations {
    LoadedEditorDeclarations::from_provider(
        ManagedEditorDeclarations {
            component_editors: component_types
                .iter()
                .map(|component_type| ComponentEditorDeclaration {
                    component_type: (*component_type).into(),
                    editor_type: format!("{component_type}Editor"),
                    level: acacia_script_manifest::editor::DeclarationLevel::Project,
                })
                .collect(),
            ..Default::default()
        },
        ExtensionProvider::CoreClr,
    )
}

#[test]
fn startup_declaration_replacement_publishes_after_the_session_job() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    handle
        .with_session(|session| {
            apply_startup_component_editors(
                session,
                &managed_editors(&[
                    "script://GameAssembly/Kept",
                    "script://GameAssembly/Removed",
                ]),
                &[],
            )
        })
        .unwrap();
    let before = handle.read();

    let result = handle
        .with_session(|session| {
            apply_startup_component_editors(
                session,
                &managed_editors(&["script://GameAssembly/Kept"]),
                &[],
            )
        })
        .unwrap();
    assert_eq!(result.refresh_hints, vec![EditorRefreshHint::Inspector]);
    assert!(handle.read().version > before.version);
    assert_eq!(
        handle
            .with_session(|session| session.component_editors())
            .unwrap(),
        ["script://GameAssembly/Kept"]
    );

    handle
        .with_session(|session| {
            apply_startup_component_editors(session, &LoadedEditorDeclarations::default(), &[])
        })
        .unwrap();
    assert!(
        handle
            .with_session(|session| session.component_editors())
            .unwrap()
            .is_empty()
    );
    thread.stop().unwrap();
}
