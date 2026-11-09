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

    // SAFETY: `host` is the live handle `acacia_editor_host_create` returned above, and `request`
    // is a live `String` whose exact byte length is passed. The response JSON is never empty, so
    // `buffer.ptr` is a non-null boxed slice of `buffer.len` initialized bytes; it is copied into
    // `response` before being freed exactly once, and `host` is destroyed once, after its last use.
    let response_json = unsafe {
        let buffer = acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len());
        let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len);
        let response = std::str::from_utf8(bytes).unwrap().to_string();
        acacia_editor_host_free_buffer(buffer.id);
        acacia_editor_host_destroy(host);
        response
    };
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

    assert_eq!(response.value, Some("Edit".into()));
}

#[test]
fn host_c_abi_rejects_and_frees_a_null_empty_request() {
    let host = acacia_editor_host_create();
    // SAFETY: `host` is live from `acacia_editor_host_create`, and a null request with length `0`
    // meets `acacia_editor_host_dispatch_json`'s contract, which needs request bytes only when
    // `request_len` is non-zero. The returned error JSON is a non-empty buffer of `buffer.len`
    // bytes, copied out before its single free, and `host` is destroyed once afterwards.
    let response_json = unsafe {
        let buffer = acacia_editor_host_dispatch_json(host, std::ptr::null(), 0);
        let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len);
        let response = std::str::from_utf8(bytes).unwrap().to_string();
        acacia_editor_host_free_buffer(buffer.id);
        acacia_editor_host_destroy(host);
        response
    };
    let response = acacia_editor_protocol::decode_response(&response_json).unwrap();
    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_c_abi_refuses_freed_and_forged_buffer_ids() {
    let host = acacia_editor_host_create();
    let request = serde_json::to_string(&EditorHostRequest::new(
        "Acacia.Editor.EditorApplication.PlayModeState",
    ))
    .unwrap();

    // SAFETY: `host` is the live handle `acacia_editor_host_create` returned above, and `request`
    // is a live `String` whose exact byte length is passed. The second response may reuse the
    // freed slot of the first; none of the frees before the copy names `second.id`, so its
    // non-empty bytes are still live when copied. `host` is destroyed once, after its last use.
    let (first, second, response_json) = unsafe {
        let first = acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len());
        acacia_editor_host_free_buffer(first.id);
        let second = acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len());
        acacia_editor_host_free_buffer(first.id);
        acacia_editor_host_free_buffer(second.id ^ (1 << 32));
        acacia_editor_host_free_buffer(0);
        let bytes = std::slice::from_raw_parts(second.ptr, second.len);
        let response = std::str::from_utf8(bytes).unwrap().to_string();
        acacia_editor_host_free_buffer(second.id);
        acacia_editor_host_free_buffer(second.id);
        acacia_editor_host_destroy(host);
        (first.id, second.id, response)
    };
    assert_ne!(first, 0);
    assert_ne!(second, first, "a freed id is never issued again");
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();
    assert_eq!(response.value, Some("Edit".into()));
}

#[test]
fn host_reports_script_reload_state_policy_and_lock() {
    let mut host = EditorFixture::new();

    let initial = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(initial.is_success());
    let initial_value = initial.value.as_ref().expect("state value");
    assert_eq!(string_field(initial_value, "state"), "Idle");
    assert_eq!(string_field(initial_value, "policy"), "ReloadAndContinue");
    assert!(!bool_field(initial_value, "locked"));

    let locked = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.LockScriptReload",
    ));
    assert!(locked.is_success());
    let after_lock = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(bool_field(
        after_lock.value.as_ref().expect("state value"),
        "locked"
    ));

    let unlocked = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.UnlockScriptReload",
    ));
    assert!(unlocked.is_success());
    let after_unlock = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(!bool_field(
        after_unlock.value.as_ref().expect("state value"),
        "locked"
    ));
}

#[test]
fn host_script_change_policy_accepts_only_canonical_names() {
    let mut host = EditorFixture::new();

    let accepted = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Scripting.SetScriptChangePolicy")
            .with_argument("policy", "ReloadAfterPlay".into()),
    );
    assert!(accepted.is_success());
    let value = accepted.value.as_ref().expect("policy value");
    assert_eq!(string_field(value, "policy"), "ReloadAfterPlay");

    let rejected = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Scripting.SetScriptChangePolicy")
            .with_argument("policy", "reload_after_play".into()),
    );
    assert_eq!(
        rejected.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}
