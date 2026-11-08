#![cfg(all(feature = "script-replication", not(target_arch = "wasm32")))]

#[cfg(feature = "ffi-quic")]
use std::mem::MaybeUninit;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;

use acacia_app::App;
use acacia_net::core::transport::loopback::LoopbackFabric;
#[cfg(feature = "ffi-quic")]
use acacia_net::ffi::{
    FfiByteSlice, FfiJoinTicketValidator, acacia_net_quic_host_authenticated_v1,
    acacia_net_quic_listen_authenticated_v1, net_status,
};
use acacia_net::{NetError, NetPlugin, NetworkSession, SessionState, TransportConfig};
#[cfg(feature = "ffi-quic")]
use acacia_scripting_core::abi::Out;

static TEST_GATE: Mutex<()> = Mutex::new(());

struct ServiceStartBlock;

impl ServiceStartBlock {
    fn enter() -> Self {
        acacia_scripting_core::dispatch::allow_managed_play_service_starts();
        acacia_scripting_core::dispatch::block_managed_play_service_starts();
        Self
    }
}

impl Drop for ServiceStartBlock {
    fn drop(&mut self) {
        acacia_scripting_core::dispatch::allow_managed_play_service_starts();
        acacia_scripting_core::dispatch::finish_managed_play();
    }
}

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn loopback(fabric: &LoopbackFabric, port: u16) -> TransportConfig {
    TransportConfig::Loopback {
        fabric: fabric.clone(),
        local: addr(port),
    }
}

fn assert_blocked<T>(operation: &str, result: Result<T, NetError>) {
    match result {
        Err(NetError::Transport(detail)) => assert!(
            detail.contains("service starts are blocked"),
            "{operation} returned an unrelated transport error: {detail}"
        ),
        Err(error) => panic!("{operation} returned the wrong error: {error}"),
        Ok(_) => panic!("{operation} bypassed managed-play admission"),
    }
}

#[cfg(feature = "ffi-quic")]
enum BlockedAuthority {
    Listen,
    Host,
}

#[cfg(feature = "ffi-quic")]
type QuicAuthorityStart = for<'a> unsafe extern "C" fn(
    *const u8,
    i32,
    *const FfiByteSlice,
    i32,
    *const u8,
    i32,
    Option<FfiJoinTicketValidator>,
    usize,
    Out<'a, u64>,
) -> u32;

#[cfg(feature = "ffi-quic")]
fn call_blocked_authority(authority: BlockedAuthority, validator_lease: &mut u64) -> u32 {
    let start: QuicAuthorityStart = match authority {
        BlockedAuthority::Listen => acacia_net_quic_listen_authenticated_v1,
        BlockedAuthority::Host => acacia_net_quic_host_authenticated_v1,
    };
    let mut lease = MaybeUninit::new(*validator_lease);
    // SAFETY: every absent input buffer is represented as null plus zero.
    let status = unsafe {
        start(
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            None,
            0,
            Some(&mut lease),
        )
    };
    // SAFETY: `lease` starts initialized from `*validator_lease` and the export
    // only overwrites it.
    *validator_lease = unsafe { lease.assume_init() };
    status
}

#[test]
fn managed_play_blocks_every_session_start_path() {
    let _test_gate = TEST_GATE.lock().unwrap_or_else(|error| error.into_inner());
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(loopback(&fabric, 7600))
            .same_thread(),
    );
    let blocked = ServiceStartBlock::enter();
    let net = app.world.resource::<NetworkSession>();

    assert_blocked("start_client", net.start_client(addr(7601)));
    assert_blocked(
        "start_client_with",
        net.start_client_with(addr(7601), loopback(&fabric, 7600)),
    );
    assert_blocked("start_server", net.start_server(addr(7600)));
    assert_blocked(
        "start_server_with",
        net.start_server_with(addr(7600), loopback(&fabric, 7600)),
    );
    assert_blocked(
        "start_server_and_wait",
        net.start_server_and_wait(addr(7600), Duration::from_millis(1)),
    );
    assert_blocked(
        "start_server_with_and_wait",
        net.start_server_with_and_wait(
            addr(7600),
            loopback(&fabric, 7600),
            Duration::from_millis(1),
        ),
    );
    assert_blocked("start_host", net.start_host(addr(7600)));
    assert_blocked(
        "start_host_with",
        net.start_host_with(addr(7600), loopback(&fabric, 7600)),
    );
    assert_blocked(
        "start_host_with_and_wait",
        net.start_host_with_and_wait(
            addr(7600),
            loopback(&fabric, 7600),
            Duration::from_millis(1),
        ),
    );
    assert_blocked("listen", net.listen(addr(7600)));
    assert_blocked(
        "listen_with",
        net.listen_with(addr(7600), loopback(&fabric, 7600)),
    );
    assert_blocked("connect", net.connect(addr(7601)));
    assert_blocked(
        "connect_with",
        net.connect_with(addr(7601), loopback(&fabric, 7600)),
    );

    assert_eq!(net.status().state, SessionState::Stopped);
    drop(blocked);
}

#[cfg(feature = "ffi-quic")]
#[test]
fn managed_play_blocks_direct_quic_authority_ffi_before_parsing_credentials() {
    let _test_gate = TEST_GATE.lock().unwrap_or_else(|error| error.into_inner());
    let _blocked = ServiceStartBlock::enter();
    let mut validator_lease = u64::MAX;
    let listen_status = call_blocked_authority(BlockedAuthority::Listen, &mut validator_lease);
    assert_eq!(listen_status, net_status::Conflict);
    assert_eq!(validator_lease, 0);

    validator_lease = u64::MAX;
    let host_status = call_blocked_authority(BlockedAuthority::Host, &mut validator_lease);
    assert_eq!(host_status, net_status::Conflict);
    assert_eq!(validator_lease, 0);
    assert!(
        acacia_scripting_core::error_buffer::peek_last_error()
            .contains("network service starts are blocked")
    );
}
