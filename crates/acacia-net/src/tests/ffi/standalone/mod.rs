use std::mem::MaybeUninit;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;

use super::super::super::support::status_ok;
use super::super::super::tests::{STANDALONE_TEST_GATE, reset_standalone_test_state};
use super::super::{FfiByteSlice, acacia_net_managed_validator_revoke_v1};
use super::{
    FfiStandaloneQuicServer, STANDALONE_SESSIONS,
    acacia_net_standalone_create_quic_server_authenticated_v1, acacia_net_standalone_destroy,
};
use crate::QuicLocalDevelopmentIdentity;

extern "C" fn accept_validator(_context: usize, _ticket_ptr: *const u8, _ticket_len: i32) -> u8 {
    1
}

fn create_quic_server(
    address: &[u8],
    certificate: &[u8],
    private_key: &[u8],
    server: &mut FfiStandaloneQuicServer,
) -> u32 {
    let address_len = i32::try_from(address.len()).expect("address exceeds i32 capacity");
    let certificate_slice = FfiByteSlice {
        ptr: certificate.as_ptr(),
        len: i32::try_from(certificate.len()).expect("certificate exceeds i32 capacity"),
    };
    let private_key_len =
        i32::try_from(private_key.len()).expect("private key exceeds i32 capacity");
    let mut out = MaybeUninit::new(*server);
    // SAFETY: every pointer has its exact checked length, all buffers outlive the synchronous
    // call, and `accept_validator` does not dereference its opaque context or ticket.
    let status = unsafe {
        acacia_net_standalone_create_quic_server_authenticated_v1(
            address.as_ptr(),
            address_len,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key_len,
            Some(accept_validator),
            1,
            Some(&mut out),
        )
    };
    // SAFETY: `out` starts initialized from `*server` and the export only overwrites it.
    *server = unsafe { out.assume_init() };
    status
}

/// Regression: the handle and the validator lease come back in one out struct.
#[test]
fn quic_server_reports_handle_and_lease_in_one_struct() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();
    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = FfiStandaloneQuicServer {
        handle: u64::MAX,
        validator_lease: u64::MAX,
    };
    let status = create_quic_server(
        b"127.0.0.1:0",
        development.certificate_der(),
        development.private_key_der(),
        &mut server,
    );
    assert_eq!(status, status_ok(), "{}", peek_last_error());
    assert_ne!(server.handle, 0);
    assert_ne!(server.validator_lease, 0);
    assert_eq!(
        acacia_net_standalone_destroy(Some(&mut server.handle)),
        status_ok()
    );
    assert_eq!(server.handle, 0);
    assert_eq!(
        acacia_net_managed_validator_revoke_v1(server.validator_lease),
        status_ok()
    );
    reset_standalone_test_state();
}

#[test]
fn quic_server_failed_listen_destroys_the_session_and_zeroes_the_struct() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();
    let mut server = FfiStandaloneQuicServer {
        handle: u64::MAX,
        validator_lease: u64::MAX,
    };
    let status = create_quic_server(b"not an address", b"certificate", b"key", &mut server);
    assert_ne!(status, status_ok());
    assert_eq!(server, FfiStandaloneQuicServer::default());
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_none()));
    reset_standalone_test_state();
}

#[test]
fn quic_server_rejects_a_null_out_struct() {
    // SAFETY: the null output is rejected before any input is read.
    let status = unsafe {
        acacia_net_standalone_create_quic_server_authenticated_v1(
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            None,
            0,
            None,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert_eq!(peek_last_error(), "out_server: null pointer");
}
