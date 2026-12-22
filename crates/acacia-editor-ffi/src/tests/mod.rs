use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_scripting_core::StatusCode;

use crate::{
    AcaciaEditorHostBuffer, acacia_editor_host_destroy, acacia_editor_host_dispatch_json,
    acacia_editor_host_free_buffer, create_editor_host,
};

fn create_test_host() -> u64 {
    create_editor_host(|_| {})
}

fn read_and_free_response(buffer: AcaciaEditorHostBuffer) -> EditorHostResponse {
    assert_ne!(buffer.id, 0);
    assert!(!buffer.ptr.is_null());
    assert_ne!(buffer.len, 0);
    // SAFETY: `buffer` is a live non-empty response owned by `RESPONSES` until
    // `acacia_editor_host_free_buffer` releases it below.
    let response_json = unsafe {
        let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len);
        std::str::from_utf8(bytes).unwrap().to_owned()
    };
    assert_eq!(acacia_editor_host_free_buffer(buffer.id), StatusCode::Ok);
    acacia_editor_protocol::decode_response(&response_json).unwrap()
}

#[test]
fn ffi_handle_owns_the_explicit_host_session_pair() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
    let mut handle = crate::AcaciaEditorHostHandle {
        host: acacia_editor::host::EditorHost::new(),
        session: acacia_editor::session::EditorSession::new(),
    };
    let crate::AcaciaEditorHostHandle { host, session } = &mut handle;
    let host: &acacia_editor::host::EditorHost = host;
    let session: &mut acacia_editor::session::EditorSession = session;
    let request = serde_json::to_string(&EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PlayModeState",
    ))
    .unwrap();
    let response_json = host.dispatch_json(session, &request);
    let response = acacia_editor_protocol::decode_response(&response_json).unwrap();
    assert_eq!(response.value, Some("Edit".into()));
}

#[test]
fn host_c_abi_dispatches_json_requests() {
    let host = create_test_host();
    assert_ne!(host, 0);
    let request = serde_json::to_string(&EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PlayModeState",
    ))
    .unwrap();

    // SAFETY: `request` is a live string whose exact byte length is passed.
    let buffer = unsafe { acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len()) };
    let response = read_and_free_response(buffer);
    assert_eq!(response.value, Some("Edit".into()));
    assert_eq!(acacia_editor_host_destroy(host), StatusCode::Ok);
}

#[test]
fn host_c_abi_rejects_and_frees_a_null_empty_request() {
    let host = create_test_host();
    // SAFETY: null request with length 0 requires no readable memory.
    let buffer = unsafe { acacia_editor_host_dispatch_json(host, std::ptr::null(), 0) };
    let response = read_and_free_response(buffer);
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    assert_eq!(acacia_editor_host_destroy(host), StatusCode::Ok);
}

#[test]
fn host_c_abi_rejects_invalid_utf8_request() {
    let host = create_test_host();
    let bad = [0xff_u8, 0xfe_u8];
    // SAFETY: `bad` points to 2 readable bytes.
    let buffer = unsafe { acacia_editor_host_dispatch_json(host, bad.as_ptr(), bad.len()) };
    let response = read_and_free_response(buffer);
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    assert_eq!(acacia_editor_host_destroy(host), StatusCode::Ok);
}

#[test]
fn host_c_abi_refuses_freed_and_forged_buffer_ids() {
    let host = create_test_host();
    let request = serde_json::to_string(&EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PlayModeState",
    ))
    .unwrap();

    // SAFETY: `request` is a live string whose exact byte length is passed.
    let first = unsafe { acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len()) };
    assert_eq!(acacia_editor_host_free_buffer(first.id), StatusCode::Ok);
    // SAFETY: `request` is a live string whose exact byte length is passed.
    let second = unsafe { acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len()) };
    assert_ne!(first.id, 0);
    assert_ne!(second.id, first.id, "a freed id is never issued again");
    assert_eq!(acacia_editor_host_free_buffer(first.id), StatusCode::InvalidHandle);
    assert_eq!(
        acacia_editor_host_free_buffer(second.id.wrapping_add(1 << 32)),
        StatusCode::InvalidHandle
    );
    assert_eq!(acacia_editor_host_free_buffer(0), StatusCode::InvalidArgument);

    let second_id = second.id;
    let response = read_and_free_response(second);
    assert_eq!(acacia_editor_host_free_buffer(second_id), StatusCode::InvalidHandle);
    assert_eq!(acacia_editor_host_destroy(host), StatusCode::Ok);
    assert_eq!(response.value, Some("Edit".into()));
}

#[test]
fn host_c_abi_rejects_double_destroy_and_stale_host_ids() {
    let first = create_test_host();
    assert_ne!(first, 0);
    assert_eq!(acacia_editor_host_destroy(0), StatusCode::InvalidArgument);
    assert_eq!(acacia_editor_host_destroy(first), StatusCode::Ok);
    assert_eq!(acacia_editor_host_destroy(first), StatusCode::InvalidHandle);

    let second = create_test_host();
    assert_ne!(second, 0);
    assert_ne!(second, first, "reused host slot must advance generation");
    assert_eq!(acacia_editor_host_destroy(first), StatusCode::InvalidHandle);

    let request = serde_json::to_string(&EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PlayModeState",
    ))
    .unwrap();
    // SAFETY: `request` is a live string whose exact byte length is passed.
    let zero_buf = unsafe { acacia_editor_host_dispatch_json(0, request.as_ptr(), request.len()) };
    assert_eq!(
        read_and_free_response(zero_buf).error.unwrap().kind,
        EditorHostErrorKind::HostFailure
    );
    // SAFETY: `request` is a live string whose exact byte length is passed.
    let stale_buf = unsafe { acacia_editor_host_dispatch_json(first, request.as_ptr(), request.len()) };
    assert_eq!(
        read_and_free_response(stale_buf).error.unwrap().kind,
        EditorHostErrorKind::HostFailure
    );
    // SAFETY: `request` is a live string whose exact byte length is passed.
    let live_buf = unsafe { acacia_editor_host_dispatch_json(second, request.as_ptr(), request.len()) };
    assert_eq!(read_and_free_response(live_buf).value, Some("Edit".into()));

    assert_eq!(acacia_editor_host_destroy(second), StatusCode::Ok);
    assert_eq!(acacia_editor_host_destroy(second), StatusCode::InvalidHandle);
}
