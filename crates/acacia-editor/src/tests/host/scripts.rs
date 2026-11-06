use super::*;

#[test]
fn host_attaches_and_detaches_scripts_over_routes() {
    let (mut host, node_id) = script_attach_host();

    let available = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.GetAttachableScripts")
            .with_argument("node", node_id.clone().into()),
    );
    let Some(EditorHostValue::List(scripts)) = available.value else {
        panic!("expected script list");
    };
    assert_eq!(
        scripts,
        vec![EditorHostValue::String("Game.SampleBehaviour".into())]
    );

    let attach = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.AttachScript")
            .with_argument("node", node_id.clone().into())
            .with_argument("script", "Game.SampleBehaviour".into()),
    );
    assert!(attach.is_success(), "attach failed: {:?}", attach.error);
    assert!(
        host.session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .unwrap()
            .scripts
            .contains_key("Game.SampleBehaviour")
    );

    // The script no longer appears as attachable once attached.
    let available = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.GetAttachableScripts")
            .with_argument("node", node_id.clone().into()),
    );
    let Some(EditorHostValue::List(scripts)) = available.value else {
        panic!("expected script list");
    };
    assert!(scripts.is_empty());

    let detach = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.DetachScript")
            .with_argument("node", node_id.clone().into())
            .with_argument("script", "Game.SampleBehaviour".into()),
    );
    assert!(detach.is_success(), "detach failed: {:?}", detach.error);
    assert!(
        !host
            .session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .unwrap()
            .scripts
            .contains_key("Game.SampleBehaviour")
    );
}

#[test]
fn host_attach_script_requires_script_argument() {
    let (mut host, node_id) = script_attach_host();
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.AttachScript")
            .with_argument("node", node_id.into()),
    );
    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_dispatches_serialized_json_requests() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    let request = serde_json::to_string(&EditorHostRequest::new(
        "Acacia.Editor.EditorApplication.Session",
    ))
    .unwrap();

    let response_json = host.dispatch_json(&request);
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "projectName"), "sample-project");
}

#[test]
fn host_serialized_dispatch_reports_bad_payloads() {
    let mut host = EditorFixture::new();

    let response_json = host.dispatch_json("{");
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("Invalid editor host request JSON"));
}

#[test]
fn host_c_abi_dispatches_json_requests() {
    let host = acacia_editor_host_create();
    let request = serde_json::to_string(&EditorHostRequest::new(
        "Acacia.Editor.EditorApplication.PlayModeState",
    ))
    .unwrap();

    let response_json = unsafe {
        let buffer = acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len());
        let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len);
        let response = std::str::from_utf8(bytes).unwrap().to_string();
        acacia_editor_host_free_buffer(buffer);
        acacia_editor_host_destroy(host);
        response
    };
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

    assert_eq!(response.value, Some("Edit".into()));
}

#[test]
fn host_c_abi_rejects_and_frees_a_null_empty_request() {
    let host = acacia_editor_host_create();
    let response_json = unsafe {
        let buffer = acacia_editor_host_dispatch_json(host, std::ptr::null(), 0);
        let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len);
        let response = std::str::from_utf8(bytes).unwrap().to_string();
        acacia_editor_host_free_buffer(buffer);
        acacia_editor_host_destroy(host);
        response
    };
    let response = acacia_editor_protocol::decode_response(&response_json).unwrap();
    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}
