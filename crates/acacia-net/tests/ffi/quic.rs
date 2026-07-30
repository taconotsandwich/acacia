#[cfg(feature = "quic")]
use super::*;

#[test]
#[cfg(feature = "quic")]
fn quic_host_ffi_starts_host_without_self_dial() {
    clear_world_ptr();
    acacia_clear_error();

    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    let world_ptr: *mut acacia_ecs::World = &mut app.world;
    assert!(set_world_ptr(world_ptr));

    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let certificate = development.certificate_der();
    let certificate_slice = FfiByteSlice {
        ptr: certificate.as_ptr(),
        len: certificate.len() as i32,
    };
    let private_key = development.private_key_der();
    let address = b"127.0.0.1:0";
    let mut validator_lease = 0;
    let status = unsafe {
        ffi::acacia_net_quic_host_authenticated_v1(
            address.as_ptr(),
            address.len() as i32,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key.len() as i32,
            Some(accept_bounded_join_ticket),
            1,
            &mut validator_lease,
        )
    };
    assert_eq!(status, StatusCode::Ok as u32, "{}", read_error());
    assert_ne!(validator_lease, 0);

    app.run_once();
    let session = app.world.resource::<NetworkSession>();
    let status = session.status();
    assert_eq!(status.role, SessionRole::Host);
    assert_eq!(status.state, SessionState::Listening);
    assert!(session.connections().is_empty());
    let first_generation = status.generation;

    let stop_status = ffi::acacia_net_stop();
    assert_eq!(stop_status, StatusCode::Ok as u32, "{}", read_error());
    assert_eq!(
        ffi::acacia_net_managed_validator_revoke_v1(validator_lease),
        StatusCode::Ok as u32
    );
    assert_eq!(
        app.world.resource::<NetworkSession>().status().state,
        SessionState::Stopped
    );

    validator_lease = 0;
    let restart_status = unsafe {
        ffi::acacia_net_quic_host_authenticated_v1(
            address.as_ptr(),
            address.len() as i32,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key.len() as i32,
            Some(accept_bounded_join_ticket),
            1,
            &mut validator_lease,
        )
    };
    assert_eq!(restart_status, StatusCode::Ok as u32, "{}", read_error());
    assert_ne!(validator_lease, 0);
    app.run_once();
    let restarted = app.world.resource::<NetworkSession>().status();
    assert_eq!(restarted.role, SessionRole::Host);
    assert_eq!(restarted.state, SessionState::Listening);
    assert_ne!(restarted.generation, first_generation);

    assert_eq!(ffi::acacia_net_stop(), StatusCode::Ok as u32);
    assert_eq!(
        ffi::acacia_net_managed_validator_revoke_v1(validator_lease),
        StatusCode::Ok as u32
    );

    clear_world_ptr();
    acacia_clear_error();
}

#[test]
#[cfg(feature = "quic")]
fn quic_ffi_has_no_credentialless_server_or_client_path() {
    clear_world_ptr();
    acacia_clear_error();
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    assert!(set_world_ptr(&mut app.world as *mut acacia_ecs::World));

    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let certificate = development.certificate_der();
    let certificate_slice = FfiByteSlice {
        ptr: certificate.as_ptr(),
        len: certificate.len() as i32,
    };
    let private_key = development.private_key_der();
    let address = b"127.0.0.1:9";
    let mut validator_lease = 0;
    let server_status = unsafe {
        ffi::acacia_net_quic_host_authenticated_v1(
            address.as_ptr(),
            address.len() as i32,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key.len() as i32,
            None,
            0,
            &mut validator_lease,
        )
    };
    assert_eq!(server_status, StatusCode::InvalidArgument as u32);
    assert_eq!(validator_lease, 0);

    let server_name = b"localhost";
    let mut connection = 0;
    let client_status = unsafe {
        ffi::acacia_net_quic_connect_pinned_certificate_authenticated_v1(
            address.as_ptr(),
            address.len() as i32,
            server_name.as_ptr(),
            server_name.len() as i32,
            certificate.as_ptr(),
            certificate.len() as i32,
            std::ptr::null(),
            0,
            &mut connection,
        )
    };
    assert_eq!(client_status, StatusCode::InvalidArgument as u32);
    assert_eq!(connection, 0);

    clear_world_ptr();
    acacia_clear_error();
}

#[test]
#[cfg(feature = "quic")]
fn quic_authority_ffi_reports_bind_failure_before_returning() {
    clear_world_ptr();
    acacia_clear_error();

    let occupied = std::net::UdpSocket::bind("127.0.0.1:0").expect("reserve UDP port");
    let occupied_addr = occupied.local_addr().expect("occupied address");
    let address = occupied_addr.to_string();

    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    assert!(set_world_ptr(&mut app.world as *mut acacia_ecs::World));

    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let certificate = development.certificate_der();
    let certificate_slice = FfiByteSlice {
        ptr: certificate.as_ptr(),
        len: certificate.len() as i32,
    };
    let private_key = development.private_key_der();
    let started = std::time::Instant::now();
    let mut validator_lease = 0;
    let status = unsafe {
        ffi::acacia_net_quic_host_authenticated_v1(
            address.as_ptr(),
            address.len() as i32,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key.len() as i32,
            Some(accept_bounded_join_ticket),
            1,
            &mut validator_lease,
        )
    };
    assert_eq!(status, net_status::Transport, "{}", read_error());
    assert_eq!(validator_lease, 0);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "authority bind acknowledgement exceeded its bounded wait"
    );

    let mut snapshot = FfiSessionStatus::default();
    assert_eq!(
        unsafe { ffi::acacia_net_session_status(&mut snapshot) },
        StatusCode::Ok as u32
    );
    assert_eq!(snapshot.role, FfiSessionRole::Offline as u8);
    assert_eq!(snapshot.state, FfiSessionState::Stopped as u8);
    assert!(snapshot.generation > 0);

    let mut event = FfiNetEvent::default();
    let mut count = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_drain_events(&mut event, 1, &mut count) },
        StatusCode::Ok as u32
    );
    assert_eq!(count, 1);
    assert_eq!(event.kind, FfiNetEventKind::Error as u8);
    assert!(!event_detail(&event).is_empty());

    clear_world_ptr();
    drop(occupied);
    acacia_clear_error();
}

#[test]
#[cfg(feature = "quic")]
fn local_development_identity_ffi_is_bounded_and_persistable() {
    let server_name = b"localhost";
    let mut tiny_certificate = [0u8; 1];
    let mut tiny_private_key = [0u8; 1];
    let mut required_certificate = 0;
    let mut required_private_key = 0;
    let status = unsafe {
        ffi::acacia_net_quic_generate_local_development_identity(
            server_name.as_ptr(),
            server_name.len() as i32,
            tiny_certificate.as_mut_ptr(),
            tiny_certificate.len() as i32,
            &mut required_certificate,
            tiny_private_key.as_mut_ptr(),
            tiny_private_key.len() as i32,
            &mut required_private_key,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert!(required_certificate > tiny_certificate.len() as i32);
    assert!(required_private_key > tiny_private_key.len() as i32);

    let mut certificate = vec![0u8; required_certificate as usize + 1024];
    let mut private_key = vec![0u8; required_private_key as usize + 1024];
    let mut certificate_len = 0;
    let mut private_key_len = 0;
    let status = unsafe {
        ffi::acacia_net_quic_generate_local_development_identity(
            server_name.as_ptr(),
            server_name.len() as i32,
            certificate.as_mut_ptr(),
            certificate.len() as i32,
            &mut certificate_len,
            private_key.as_mut_ptr(),
            private_key.len() as i32,
            &mut private_key_len,
        )
    };
    assert_eq!(status, StatusCode::Ok as u32, "{}", read_error());
    certificate.truncate(certificate_len as usize);
    private_key.truncate(private_key_len as usize);
    acacia_net::QuicServerIdentity::from_der(vec![certificate.clone()], private_key)
        .expect("exported DER identity must be reusable");
    acacia_net::QuicClientTrust::pinned_certificate("localhost", certificate)
        .expect("exported certificate must be pinnable");
    acacia_clear_error();
}
