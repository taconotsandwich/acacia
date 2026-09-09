use crate::managed_editor::{
    apply_startup_inspector_editors, ComponentTypeDeclaration, InspectorEditorDeclaration,
    ManagedEditorDeclarations,
};

use super::*;

fn declaration(id: &str, name: &str) -> InspectorEditorDeclaration {
    InspectorEditorDeclaration {
        id: id.into(),
        component_type: ComponentTypeDeclaration {
            stable_id: "FixtureComponent".into(),
            display_name: "Fixture Component".into(),
        },
        display_name: name.into(),
        priority: 10,
    }
}

fn registered_ids(handle: &SessionHandle) -> Vec<String> {
    let response = handle.dispatch(EditorHostRequest::new(
        api::INSPECTION_INSPECTOR_EDITOR_REGISTRY_GET_REGISTERED_EDITORS,
    ));
    assert!(response.error.is_none(), "{response:?}");
    let Some(EditorHostValue::List(entries)) = response.value else {
        panic!("registered editors must be a list");
    };
    let mut ids = entries
        .into_iter()
        .map(|entry| {
            let EditorHostValue::Object(mut fields) = entry else {
                panic!("registered editor must be an object");
            };
            let Some(EditorHostValue::String(id)) = fields.remove("id") else {
                panic!("registered editor must have an id");
            };
            id
        })
        .collect::<Vec<_>>();
    ids.sort();
    ids
}

#[test]
fn startup_declaration_replacement_publishes_after_the_session_job() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    handle
        .with_session(|session| {
            session.register_inspector_editor(acacia_editor::session::InspectorEditorDescriptor {
                id: "explicit".into(),
                component_type: "FixtureComponent".into(),
                display_name: "Registered by API".into(),
                priority: 20,
            });
            apply_startup_inspector_editors(
                session,
                &ManagedEditorDeclarations {
                    inspector_editors: vec![
                        declaration("startup.kept", "Before rebuild"),
                        declaration("startup.removed", "Removed by rebuild"),
                    ],
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let before = handle.read();

    let result = handle
        .with_session(|session| {
            apply_startup_inspector_editors(
                session,
                &ManagedEditorDeclarations {
                    inspector_editors: vec![declaration("startup.kept", "After rebuild")],
                    ..Default::default()
                },
            )
        })
        .unwrap();
    assert_eq!(result.refresh_hints, vec![EditorRefreshHint::Inspector]);
    assert_eq!(registered_ids(&handle), ["explicit", "startup.kept"]);
    let refreshed = handle.read();
    assert!(refreshed.version > before.version);
    assert_eq!(
        refreshed.snapshot.inspector_editors[1].display_name,
        "After rebuild"
    );

    handle
        .with_session(|session| {
            apply_startup_inspector_editors(session, &ManagedEditorDeclarations::default())
        })
        .unwrap();
    assert_eq!(registered_ids(&handle), ["explicit"]);
    assert_eq!(before.snapshot.inspector_editors.len(), 3);
    assert_eq!(
        before.snapshot.inspector_editors[1].display_name,
        "Before rebuild"
    );
    assert_eq!(refreshed.snapshot.inspector_editors.len(), 2);
    thread.stop().unwrap();
}
