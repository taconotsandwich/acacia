use super::*;
use acacia_ffi_abi::Out;
use acacia_net::NetPlugin;
use acacia_net::core::net::NetSession;
use acacia_net::engine::connection_id;
#[cfg(feature = "quic")]
use acacia_net::{AuthHandler, AuthResult};

pub(super) static STANDALONE_TEST_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn reset_standalone_test_state() {
    let registered = STANDALONE_SESSIONS.with(|sessions| sessions.borrow_mut().take());
    if let Some((handle, session)) = registered {
        let mut failures = Vec::new();
        standalone::shutdown_and_drop_standalone_session(handle, session, &mut failures);
        assert!(failures.is_empty(), "{}", failures.join("; "));
    }
    ACTIVE_STANDALONE_SESSION_COUNT.store(0, Ordering::SeqCst);
    STANDALONE_SESSION_INVARIANT_BROKEN.store(false, Ordering::SeqCst);
    acacia_scripting_core::dispatch::finish_managed_play();
    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
}

pub(super) fn call_standalone_create(handle: &mut u64) -> u32 {
    acacia_net_standalone_create(Out::from(handle))
}

fn call_standalone_tick(handle: u64) -> u32 {
    acacia_net_standalone_tick(handle)
}

pub(super) fn call_standalone_destroy(handle: &mut u64) -> u32 {
    acacia_net_standalone_destroy(Some(handle))
}

fn read_last_error(buffer: &mut [u8]) -> usize {
    let capacity = i32::try_from(buffer.len()).expect("last-error buffer exceeds i32 capacity");
    // SAFETY: `buffer` is writable for exactly `capacity` bytes and outlives the synchronous call.
    let len = unsafe { acacia_scripting_core::error_buffer::acacia_error_get_last(buffer.as_mut_ptr(), capacity) };
    usize::try_from(len).expect("last-error length must be non-negative")
}

#[cfg(feature = "quic")]
struct BlockingValidatorState {
    entered: std::sync::atomic::AtomicBool,
    release: std::sync::atomic::AtomicBool,
}

/// Blocks until the test releases the validator.
///
/// # Safety
///
/// `context` is the address of a live `BlockingValidatorState`.
#[cfg(feature = "quic")]
unsafe extern "C" fn blocking_validator(context: usize, _ticket_ptr: *const u8, _ticket_len: i32) -> u8 {
    // SAFETY: the test derives `context` from its boxed state and retains the box until callback completion.
    let state = unsafe { &*(context as *const BlockingValidatorState) };
    state.entered.store(true, Ordering::Release);
    while !state.release.load(Ordering::Acquire) {
        std::thread::yield_now();
    }
    1
}

#[cfg(feature = "quic")]
extern "C" fn accept_validator(_context: usize, _ticket_ptr: *const u8, _ticket_len: i32) -> u8 {
    1
}

#[cfg(feature = "quic")]
fn call_quic_listen_authenticated(address: &[u8], certificate: &[u8], private_key: &[u8], lease: &mut u64) -> u32 {
    let address_len = i32::try_from(address.len()).expect("address exceeds i32 capacity");
    let certificate_len = i32::try_from(certificate.len()).expect("certificate exceeds i32 capacity");
    let private_key_len = i32::try_from(private_key.len()).expect("private key exceeds i32 capacity");
    let certificate_slice = FfiByteSlice {
        ptr: certificate.as_ptr(),
        len: certificate_len,
    };
    // SAFETY: every pointer has its exact checked length, all buffers outlive the synchronous
    // call, and `accept_validator` does not dereference its opaque context or ticket.
    unsafe {
        acacia_net_quic_listen_authenticated(
            address.as_ptr(),
            address_len,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key_len,
            Some(accept_validator),
            1,
            Out::from(lease),
        )
    }
}

#[cfg(feature = "quic")]
fn structurally_valid_join_ticket() -> Vec<u8> {
    let audience = b"test";
    let claims = b"role=player";
    let unsigned_len = acacia_net::core::join_ticket::JOIN_TICKET_PREFIX_BYTES + audience.len() + claims.len();
    let mut ticket = vec![0u8; unsigned_len + acacia_net::core::join_ticket::JOIN_TICKET_TAG_BYTES];
    ticket[..4].copy_from_slice(&acacia_net::core::join_ticket::JOIN_TICKET_MAGIC.to_be_bytes());
    ticket[4] = acacia_net::core::join_ticket::JOIN_TICKET_VERSION;
    ticket[9..17].copy_from_slice(&100u64.to_be_bytes());
    ticket[17..25].copy_from_slice(&200u64.to_be_bytes());
    ticket[25..41].fill(0x11);
    ticket[41..57].fill(0x22);
    ticket[57..59].copy_from_slice(&(audience.len() as u16).to_be_bytes());
    ticket[59..61].copy_from_slice(&(claims.len() as u16).to_be_bytes());
    ticket[61..61 + audience.len()].copy_from_slice(audience);
    ticket[61 + audience.len()..unsigned_len].copy_from_slice(claims);
    ticket
}

#[test]
fn session_stats_exports_every_counter_and_rejects_null_output() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let mut expected_stats = NetStats::default();
    expected_stats.connect_commands = 1;
    expected_stats.cancel_connect_commands = 2;
    expected_stats.disconnect_commands = 3;
    expected_stats.send_commands = 4;
    expected_stats.broadcast_commands = 5;
    expected_stats.command_backpressure = 6;
    expected_stats.command_byte_backpressure = 7;
    expected_stats.command_disconnected = 8;
    expected_stats.transport_errors = 9;
    expected_stats.connections_opened = 10;
    expected_stats.connections_closed = 11;
    expected_stats.frames_sent = 12;
    expected_stats.bytes_sent = 13;
    expected_stats.transport_payloads_received = 14;
    expected_stats.bytes_received = 15;
    expected_stats.frames_received = 16;
    expected_stats.frame_decode_errors = 17;
    expected_stats.partial_frames = 18;
    expected_stats.unknown_message_ids = 19;
    expected_stats.raw_messages_routed = 20;
    expected_stats.raw_inbox_messages_dropped = 21;
    expected_stats.raw_inbox_bytes_dropped = 22;
    expected_stats.typed_messages_routed = 23;
    expected_stats.typed_inbox_messages_dropped = 24;
    expected_stats.typed_inbox_bytes_dropped = 25;
    expected_stats.typed_decode_errors = 26;
    expected_stats.tap_messages_dropped = 27;
    expected_stats.tap_bytes_dropped = 28;
    let expected_ffi = FfiNetStats {
        connect_commands: 1,
        cancel_connect_commands: 2,
        disconnect_commands: 3,
        send_commands: 4,
        broadcast_commands: 5,
        command_backpressure: 6,
        command_byte_backpressure: 7,
        command_disconnected: 8,
        transport_errors: 9,
        connections_opened: 10,
        connections_closed: 11,
        frames_sent: 12,
        bytes_sent: 13,
        transport_payloads_received: 14,
        bytes_received: 15,
        frames_received: 16,
        frame_decode_errors: 17,
        partial_frames: 18,
        unknown_message_ids: 19,
        raw_messages_routed: 20,
        raw_inbox_messages_dropped: 21,
        raw_inbox_bytes_dropped: 22,
        typed_messages_routed: 23,
        typed_inbox_messages_dropped: 24,
        typed_inbox_bytes_dropped: 25,
        typed_decode_errors: 26,
        tap_messages_dropped: 27,
        tap_bytes_dropped: 28,
    };

    let mut app = Box::new(App::new());
    app.add_plugin(NetPlugin::new().same_thread());
    let disconnect_status = enter_world(&mut app.world, |_| acacia_net_disconnect(7)).expect("no world is bound");
    app.update();
    let session_stats = app.world.resource::<NetSession>().stats();
    let actual = enter_world(&mut app.world, |_| {
        let mut actual = FfiNetStats::default();
        assert_eq!(acacia_net_session_stats(Out::from(&mut actual)), status_ok());
        actual
    })
    .expect("no world is bound");
    let null_status = acacia_net_session_stats(Out::null());
    let null_error = peek_last_error();
    app.shutdown().expect("network test app shutdown");
    reset_standalone_test_state();
    acacia_scripting_core::error_buffer::acacia_error_clear();

    assert_eq!(FfiNetStats::from(expected_stats), expected_ffi);
    assert_eq!(disconnect_status, status_ok());
    assert_eq!(session_stats.disconnect_commands, 1);
    assert_eq!(actual, FfiNetStats::from(session_stats));
    assert_eq!(null_status, StatusCode::InvalidArgument as u32);
    assert_eq!(null_error, "out_stats: null pointer");
}

#[test]
fn disconnect_and_error_records_keep_independent_utf8_details_in_engine_queue() {
    use acacia_events::{ArenaReader, EngineEventQueue, EventBlock, EventDrainQuery, EventId, FfiEngineEvent};
    use acacia_net::core::net::{NetEvent, publish_net_event_to_queue};

    let original = "network-lost-é".repeat(64);
    let mut queue = EngineEventQueue::new();
    publish_net_event_to_queue(
        &mut queue,
        &NetEvent::Disconnected {
            conn: connection_id(7),
            reason: DisconnectReason::Lost(original.clone()),
        },
    );
    publish_net_event_to_queue(
        &mut queue,
        &NetEvent::Error {
            conn: Some(connection_id(1)),
            error: "first failure".into(),
        },
    );
    publish_net_event_to_queue(
        &mut queue,
        &NetEvent::Error {
            conn: Some(connection_id(2)),
            error: "second failure".into(),
        },
    );

    let mut out = [FfiEngineEvent::default(); 8];
    let mut arena = vec![0; queue.open_arena_len()];
    let info = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::VIDEO_NET_MASK,
            entity_filter: 0,
            cursor: 0,
            flags: acacia_events::DRAIN_FLAG_ADVANCE_CURSOR,
        },
        &mut out,
        &mut arena,
    );
    assert_eq!(info.read_count, 3);
    assert_eq!(out[0].event_id, EventId::NET_DISCONNECTED.value());
    assert_eq!(out[0].u32_0, FfiDisconnectReason::Lost as u32);
    let d0 =
        ArenaReader::new(&arena[out[0].payload_offset as usize..(out[0].payload_offset + out[0].payload_len) as usize])
            .read_str()
            .expect("lost reason utf-8")
            .to_owned();
    assert_eq!(d0, original);

    let d1 =
        ArenaReader::new(&arena[out[1].payload_offset as usize..(out[1].payload_offset + out[1].payload_len) as usize])
            .read_str()
            .expect("first failure");
    let d2 =
        ArenaReader::new(&arena[out[2].payload_offset as usize..(out[2].payload_offset + out[2].payload_len) as usize])
            .read_str()
            .expect("second failure");
    assert_eq!(d1, "first failure");
    assert_eq!(d2, "second failure");
}

#[test]
#[cfg(feature = "quic")]
fn validator_revocation_waits_for_callback_and_retained_authenticator_fails_closed() {
    let state = Box::new(BlockingValidatorState {
        entered: std::sync::atomic::AtomicBool::new(false),
        release: std::sync::atomic::AtomicBool::new(false),
    });
    let context = (&*state as *const BlockingValidatorState) as usize;
    let lease = Arc::new(ManagedValidatorLease::new(blocking_validator, context));
    let authenticator = lease.clone();
    let ticket = structurally_valid_join_ticket();
    let authorize = std::thread::spawn(move || authenticator.authorize("127.0.0.1:1".parse().unwrap(), &ticket));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while !state.entered.load(Ordering::Acquire) {
        assert!(std::time::Instant::now() < deadline, "validator did not enter");
        std::thread::yield_now();
    }

    let (attempting_tx, attempting_rx) = std::sync::mpsc::channel();
    let (revoked_tx, revoked_rx) = std::sync::mpsc::channel();
    let revoking_lease = lease.clone();
    let revoke = std::thread::spawn(move || {
        attempting_tx.send(()).unwrap();
        revoking_lease.revoke();
        revoked_tx.send(()).unwrap();
    });
    attempting_rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
    assert!(matches!(
        revoked_rx.recv_timeout(std::time::Duration::from_millis(25)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ));

    state.release.store(true, Ordering::Release);
    revoked_rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
    revoke.join().unwrap();
    match authorize.join().unwrap() {
        AuthResult::Accept(data) => {
            let identity = data.join_ticket.expect("accepted identity");
            assert_eq!(identity.subject.into_bytes(), [0x22; 16]);
            assert_eq!(identity.claims, b"role=player");
        }
        AuthResult::Reject(_) => panic!("in-flight validation should complete"),
    }

    drop(state);
    assert!(matches!(
        lease.authorize("127.0.0.1:1".parse().unwrap(), &structurally_valid_join_ticket()),
        AuthResult::Reject(_)
    ));
}

#[test]
#[cfg(feature = "quic")]
fn validator_lease_revoke_fails_closed_for_unknown_and_repeated_ids() {
    assert_eq!(
        acacia_net_managed_validator_revoke(0),
        StatusCode::InvalidArgument as u32
    );
    assert_eq!(
        acacia_net_managed_validator_revoke(u64::MAX),
        StatusCode::InvalidArgument as u32
    );

    let lease = Arc::new(ManagedValidatorLease::new(accept_validator, 1));
    let lease_id = register_managed_validator_lease(&lease);
    assert_eq!(acacia_net_managed_validator_revoke(lease_id), StatusCode::Ok as u32);
    assert!(matches!(
        lease.authorize("127.0.0.1:1".parse().unwrap(), &structurally_valid_join_ticket()),
        AuthResult::Reject(_)
    ));
    assert_eq!(
        acacia_net_managed_validator_revoke(lease_id),
        StatusCode::InvalidArgument as u32
    );

    let second = Arc::new(ManagedValidatorLease::new(accept_validator, 2));
    let second_id = register_managed_validator_lease(&second);
    assert_ne!(second_id, lease_id);
    assert_eq!(
        acacia_net_managed_validator_revoke(lease_id),
        StatusCode::InvalidArgument as u32
    );
    assert_eq!(acacia_net_managed_validator_revoke(second_id), StatusCode::Ok as u32);
}

#[test]
#[cfg(feature = "quic")]
fn accepted_callback_cannot_bypass_structural_join_ticket_validation() {
    let lease = ManagedValidatorLease::new(accept_validator, 1);

    let mut invalid_header = structurally_valid_join_ticket();
    invalid_header[0] ^= 0x80;
    assert!(matches!(
        lease.authorize("127.0.0.1:1".parse().unwrap(), &invalid_header),
        AuthResult::Reject(_)
    ));

    let mut invalid_subject = structurally_valid_join_ticket();
    invalid_subject[41..57].fill(0);
    assert!(matches!(
        lease.authorize("127.0.0.1:1".parse().unwrap(), &invalid_subject),
        AuthResult::Reject(_)
    ));

    let mut invalid_lifetime = structurally_valid_join_ticket();
    invalid_lifetime[9..17].copy_from_slice(&200u64.to_be_bytes());
    invalid_lifetime[17..25].copy_from_slice(&100u64.to_be_bytes());
    assert!(matches!(
        lease.authorize("127.0.0.1:1".parse().unwrap(), &invalid_lifetime),
        AuthResult::Reject(_)
    ));
}

#[test]
#[cfg(feature = "quic")]
fn failed_authority_start_returns_only_after_validator_revocation() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let certificate = development.certificate_der();
    let private_key = development.private_key_der();
    let address = b"127.0.0.1:0";
    let mut lease = u64::MAX;
    let status = call_quic_listen_authenticated(address, certificate, private_key, &mut lease);
    assert_eq!(status, net_status::WorldUnavailable);
    assert_eq!(lease, 0);
}

#[test]
fn standalone_tick_restores_registry_after_schedule_panic() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();
    let mut app = Box::new(App::new());
    app.add_exclusive_system(acacia_ecs::schedule::Phase::Update, |_world| {
        panic!("standalone schedule exploded");
    });
    let mut handle = next_standalone_session_id();
    let session = StandaloneSession::new(app)
        .ok()
        .expect("acquire standalone session lease");
    restore_standalone_session(handle, session);

    let status = call_standalone_tick(handle);
    assert_eq!(status, net_status::Transport);
    assert!(STANDALONE_SESSIONS.with(|sessions| {
        sessions
            .borrow()
            .as_ref()
            .is_some_and(|(registered_handle, _)| *registered_handle == handle)
    }));

    let mut error = [0u8; 256];
    let len = read_last_error(&mut error);
    let message = std::str::from_utf8(&error[..len.saturating_sub(1)]).unwrap();
    assert!(message.contains("standalone schedule exploded"), "{message}");

    assert_eq!(
        call_standalone_tick(handle),
        net_status::Transport,
        "a panic-damaged standalone world must not be driven again"
    );

    assert_eq!(call_standalone_destroy(&mut handle), status_ok());
    assert_eq!(handle, 0);
    reset_standalone_test_state();
}

#[test]
fn standalone_create_world_pointer_conflict_cleans_up_before_returning() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let mut occupied_world = acacia_ecs::World::new();
    enter_world(&mut occupied_world, |_| {
        let mut handle = u64::MAX;

        let status = call_standalone_create(&mut handle);

        assert_eq!(status, net_status::Conflict);
        assert_eq!(handle, 0);
        assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_none()));
        assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
        assert!(with_world(|_| ()).is_some());
        assert!(peek_last_error().contains("thread-local world pointer is already active"));
    })
    .expect("no world is bound");
    acacia_scripting_core::error_buffer::acacia_error_clear();
}

#[test]
fn standalone_destroy_consumes_session_after_fallible_and_panicking_hooks() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let calls = Arc::new(Mutex::new(Vec::new()));
    let error_calls = Arc::clone(&calls);
    let panic_calls = Arc::clone(&calls);
    let mut app = Box::new(App::new());
    app.add_shutdown_hook("fallible", move |_| {
        error_calls.lock().unwrap().push("fallible");
        Err("flush failed".into())
    });
    app.add_shutdown_hook("panicking", move |_| {
        panic_calls.lock().unwrap().push("panicking");
        panic!("join exploded")
    });
    let mut handle = next_standalone_session_id();
    let mut stale_handle = handle;
    let session = StandaloneSession::new(app)
        .ok()
        .expect("acquire standalone session lease");
    restore_standalone_session(handle, session);

    let status = call_standalone_destroy(&mut handle);

    assert_eq!(status, net_status::Transport);
    assert_eq!(handle, 0);
    assert_eq!(*calls.lock().unwrap(), vec!["panicking", "fallible"]);
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_none()));
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(with_world(|_| ()).is_none());
    let mut error = [0u8; 512];
    let len = read_last_error(&mut error);
    let message = std::str::from_utf8(&error[..len.saturating_sub(1)]).unwrap();
    assert!(message.contains("`panicking` panicked: join exploded"), "{message}");
    assert!(
        message.contains("`fallible` returned an error: flush failed"),
        "{message}"
    );
    assert_eq!(
        call_standalone_destroy(&mut stale_handle),
        StatusCode::InvalidArgument as u32
    );
    assert_ne!(stale_handle, 0);
    acacia_scripting_core::error_buffer::acacia_error_clear();
}

#[test]
fn destroy_all_consumes_session_after_shutdown_failure() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let mut app = Box::new(App::new());
    app.add_shutdown_hook("fallible", |_| Err("flush failed".into()));
    let mut handle = next_standalone_session_id();
    let session = StandaloneSession::new(app)
        .ok()
        .expect("acquire standalone session lease");
    restore_standalone_session(handle, session);

    let failure = stop_and_destroy_all_standalone_sessions(std::time::Duration::from_secs(1))
        .expect_err("shutdown failure must be reported");

    assert!(failure.to_string().contains("standalone session"), "{failure}");
    assert!(
        failure
            .to_string()
            .contains("`fallible` returned an error: flush failed"),
        "{failure}"
    );
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_none()));
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(with_world(|_| ()).is_none());
    assert_eq!(call_standalone_destroy(&mut handle), StatusCode::InvalidArgument as u32);
    assert_ne!(handle, 0);
    acacia_scripting_core::error_buffer::acacia_error_clear();
}

#[test]
fn managed_play_and_standalone_session_admission_are_mutually_exclusive() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();
    acacia_scripting_core::dispatch::finish_managed_play();
    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
    ACTIVE_STANDALONE_SESSION_COUNT.store(1, Ordering::SeqCst);

    assert!(begin_managed_play_session().is_err());
    assert!(!acacia_scripting_core::dispatch::managed_play_active());

    ACTIVE_STANDALONE_SESSION_COUNT.store(0, Ordering::SeqCst);
    begin_managed_play_session().expect("managed play must claim an idle process");
    let mut handle = u64::MAX;
    assert_eq!(call_standalone_create(&mut handle), net_status::Conflict);
    assert_eq!(handle, 0);

    finish_managed_play_session();
    acacia_scripting_core::dispatch::block_managed_play_service_starts();
    assert_eq!(call_standalone_create(&mut handle), net_status::Conflict);
    assert_eq!(handle, 0);

    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
    acacia_scripting_core::dispatch::finish_managed_play();
    reset_standalone_test_state();
}

#[test]
fn registered_managed_play_admission_counts_standalone_sessions() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();
    register();
    ACTIVE_STANDALONE_SESSION_COUNT.store(1, Ordering::SeqCst);

    let error = acacia_scripting_core::dispatch::begin_managed_play_session()
        .expect_err("registered admission must see the standalone session");
    assert!(error.to_string().contains("1 standalone network session(s)"), "{error}");
    assert!(!acacia_scripting_core::dispatch::managed_play_active());

    ACTIVE_STANDALONE_SESSION_COUNT.store(0, Ordering::SeqCst);
    acacia_scripting_core::dispatch::begin_managed_play_session()
        .expect("registered admission must claim an idle process");
    assert!(acacia_scripting_core::dispatch::managed_play_active());
    acacia_scripting_core::dispatch::finish_managed_play_session();
    assert!(!acacia_scripting_core::dispatch::managed_play_active());
    acacia_scripting_core::dispatch::stop_managed_play_sessions(std::time::Duration::from_secs(1))
        .expect("no standalone session is left to stop");

    reset_standalone_test_state();
}
