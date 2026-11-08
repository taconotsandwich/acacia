use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_http::ffi::{
    ACACIA_HTTP_ABI_V1, FfiHttpLimits, FfiHttpRequestAborted, FfiHttpRequestProbe,
    FfiHttpServerConfig, FfiHttpStartInfo, FfiHttpStats, acacia_http_abi_v1,
    acacia_http_server_aborted_drain, acacia_http_server_begin_stop,
    acacia_http_server_bound_address, acacia_http_server_clear_routes, acacia_http_server_complete,
    acacia_http_server_register_pump_callback, acacia_http_server_register_route,
    acacia_http_server_request_copy, acacia_http_server_request_probe, acacia_http_server_start,
    acacia_http_server_stats, acacia_http_server_stop, http_status,
};
use acacia_http::{
    HTTP_REQUEST_FRAME_MAGIC, HTTP_REQUEST_FRAME_V1, HTTP_RESPONSE_HEADER_FRAME_MAGIC,
    HTTP_RESPONSE_HEADER_FRAME_V1, HttpLimits, HttpPlugin, StatusCode,
};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode as ScriptStatusCode};
use acacia_scripting_ffi::ScriptingPlugin;
use acacia_scripting_ffi::ffi::node::{acacia_node_destroy, acacia_node_is_node};

use crate::common;

static SUCCESSFUL_PUMPS: AtomicUsize = AtomicUsize::new(0);
static ERROR_PUMPS: AtomicUsize = AtomicUsize::new(0);
static NO_SCOPE_PUMPS: AtomicUsize = AtomicUsize::new(0);
static DESTROY_PUMPS: AtomicUsize = AtomicUsize::new(0);
static DESTROY_TARGET: AtomicU64 = AtomicU64::new(0);
static DESTROY_TARGET_ALIVE_DURING_PUMP: AtomicBool = AtomicBool::new(false);
static PANICKING_DESTROY_TARGET: AtomicU64 = AtomicU64::new(0);
static PANICKING_DESTROY_TARGET_ALIVE_DURING_PUMP: AtomicBool = AtomicBool::new(false);

#[test]
fn http_abi_marker_is_locked() {
    assert_eq!(acacia_http_abi_v1(), ACACIA_HTTP_ABI_V1);
    assert_eq!(std::mem::size_of::<FfiHttpRequestAborted>(), 16);
    assert_eq!(std::mem::align_of::<FfiHttpRequestAborted>(), 8);
}

unsafe extern "C-unwind" fn successful_pump() -> u32 {
    let has_server = acacia_scripting_core::ffi::world_ptr::with_world(|world| {
        world.get_resource::<acacia_http::HttpServer>().is_some()
    });
    assert_eq!(has_server, Some(true));
    let mut stats = FfiHttpStats::default();
    assert_eq!(unsafe { acacia_http_server_stats(&mut stats) }, 0);
    SUCCESSFUL_PUMPS.fetch_add(1, Ordering::SeqCst);
    0
}

unsafe extern "C-unwind" fn error_pump() -> u32 {
    ERROR_PUMPS.fetch_add(1, Ordering::SeqCst);
    77
}

unsafe extern "C-unwind" fn panicking_pump() -> u32 {
    panic!("test pump panic");
}

unsafe extern "C-unwind" fn no_scope_pump() -> u32 {
    NO_SCOPE_PUMPS.fetch_add(1, Ordering::SeqCst);
    0
}

unsafe extern "C-unwind" fn destroy_pump() -> u32 {
    let target = FfiEntity(DESTROY_TARGET.load(Ordering::SeqCst));
    assert_eq!(acacia_node_destroy(target), ScriptStatusCode::Ok);
    DESTROY_TARGET_ALIVE_DURING_PUMP.store(
        acacia_node_is_node(target) == FfiBool::TRUE,
        Ordering::SeqCst,
    );
    DESTROY_PUMPS.fetch_add(1, Ordering::SeqCst);
    0
}

unsafe extern "C-unwind" fn panicking_destroy_pump() -> u32 {
    let target = FfiEntity(PANICKING_DESTROY_TARGET.load(Ordering::SeqCst));
    assert_eq!(acacia_node_destroy(target), ScriptStatusCode::Ok);
    PANICKING_DESTROY_TARGET_ALIVE_DURING_PUMP.store(
        acacia_node_is_node(target) == FfiBool::TRUE,
        Ordering::SeqCst,
    );
    panic!("test pump panic after deferred node destroy");
}

fn add_managed_http_plugins(app: &mut App) {
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(ScriptingPlugin);
    app.add_plugin(HttpPlugin::new());
}

fn ffi_limits(limits: &HttpLimits) -> FfiHttpLimits {
    FfiHttpLimits {
        max_request_target_bytes: limits.max_request_target_bytes as u64,
        max_request_headers: limits.max_request_headers as u64,
        max_request_header_bytes: limits.max_request_header_bytes as u64,
        max_request_body_bytes: limits.max_request_body_bytes as u64,
        max_response_headers: limits.max_response_headers as u64,
        max_response_header_bytes: limits.max_response_header_bytes as u64,
        max_response_body_bytes: limits.max_response_body_bytes as u64,
        max_pending_requests: limits.max_pending_requests as u64,
        max_pending_bytes: limits.max_pending_bytes as u64,
        max_connections: limits.max_connections as u64,
        max_concurrent_requests: limits.max_concurrent_requests as u64,
        request_timeout_ms: limits.request_timeout.as_millis() as u64,
    }
}

#[test]
fn registered_pump_runs_in_early_update_surfaces_fatal_status_and_contains_panics() {
    SUCCESSFUL_PUMPS.store(0, Ordering::SeqCst);
    ERROR_PUMPS.store(0, Ordering::SeqCst);
    let mut app = App::new();
    add_managed_http_plugins(&mut app);
    app.add_exclusive_system(Phase::Update, |_world| {
        assert_eq!(
            SUCCESSFUL_PUMPS.load(Ordering::SeqCst),
            1,
            "HTTP pump must run during EarlyUpdate before Update systems"
        );
    });

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(Some(successful_pump)) },
            0
        );
    })
    .expect("no world is bound");
    app.update();
    assert_eq!(SUCCESSFUL_PUMPS.load(Ordering::SeqCst), 1);
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(Some(error_pump)) },
            0
        );
    })
    .expect("no world is bound");
    let fatal = app
        .update_guarded()
        .expect_err("a nonzero managed HTTP status must terminate the tick");
    assert!(
        fatal
            .message
            .contains("HTTP managed pump returned fatal status 77"),
        "got: {}",
        fatal.message
    );
    assert_eq!(ERROR_PUMPS.load(Ordering::SeqCst), 1);
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&app.world));
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());
    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(&mut app.world);
    assert!(!acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&app.world));

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(Some(panicking_pump)) },
            0
        );
    })
    .expect("no world is bound");
    app.update();
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(None) },
            0
        );
    })
    .expect("no world is bound");
    app.update();
    assert_eq!(SUCCESSFUL_PUMPS.load(Ordering::SeqCst), 1);
    assert_eq!(ERROR_PUMPS.load(Ordering::SeqCst), 1);
}

#[test]
fn registered_pump_does_not_run_without_script_dispatch_scope() {
    NO_SCOPE_PUMPS.store(0, Ordering::SeqCst);
    let mut app = App::new();
    app.add_plugin(HttpPlugin::new());

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(Some(no_scope_pump)) },
            0
        );
    })
    .expect("no world is bound");

    app.update();

    assert_eq!(NO_SCOPE_PUMPS.load(Ordering::SeqCst), 0);
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());
}

#[test]
fn managed_http_scope_flushes_successful_destroy_and_clears_panicking_destroy() {
    DESTROY_PUMPS.store(0, Ordering::SeqCst);
    DESTROY_TARGET_ALIVE_DURING_PUMP.store(false, Ordering::SeqCst);
    PANICKING_DESTROY_TARGET_ALIVE_DURING_PUMP.store(false, Ordering::SeqCst);
    let mut app = App::new();
    add_managed_http_plugins(&mut app);

    let root = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.set_parent(child, root);
    DESTROY_TARGET.store(FfiEntity::from(root).0, Ordering::SeqCst);

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(Some(destroy_pump)) },
            0
        );
    })
    .expect("no world is bound");
    app.update();

    assert_eq!(DESTROY_PUMPS.load(Ordering::SeqCst), 1);
    assert!(DESTROY_TARGET_ALIVE_DURING_PUMP.load(Ordering::SeqCst));
    assert!(!app.world.is_alive(root));
    assert!(!app.world.is_alive(child));
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());

    let retained_root = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    let retained_child = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.set_parent(retained_child, retained_root);
    PANICKING_DESTROY_TARGET.store(FfiEntity::from(retained_root).0, Ordering::SeqCst);

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(Some(panicking_destroy_pump)) },
            0
        );
    })
    .expect("no world is bound");
    app.update();

    assert!(PANICKING_DESTROY_TARGET_ALIVE_DURING_PUMP.load(Ordering::SeqCst));
    assert!(app.world.is_alive(retained_root));
    assert!(app.world.is_alive(retained_child));
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());

    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(None) },
            0
        );
    })
    .expect("no world is bound");
    app.update();

    assert!(app.world.is_alive(retained_root));
    assert!(app.world.is_alive(retained_child));
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());
}

#[test]
fn pump_registration_reports_missing_world_and_plugin() {
    assert_eq!(
        unsafe { acacia_http_server_register_pump_callback(Some(successful_pump)) },
        http_status::WorldUnavailable
    );

    let mut app = App::new();
    enter_world(&mut app.world, |_| {
        assert_eq!(
            unsafe { acacia_http_server_register_pump_callback(Some(successful_pump)) },
            http_status::HttpMissing
        );
    })
    .expect("no world is bound");
}

#[test]
fn route_clear_requires_a_stopped_server() {
    let mut app = App::new();
    app.add_plugin(HttpPlugin::new());
    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_http_server_clear_routes(), 0);

        let config = FfiHttpServerConfig {
            limits: ffi_limits(&HttpLimits::default()),
            shutdown_grace_ms: 500,
        };
        let bind = b"127.0.0.1:0";
        let mut start = FfiHttpStartInfo::default();
        assert_eq!(
            unsafe {
                acacia_http_server_start(bind.as_ptr(), bind.len() as i32, &config, &mut start)
            },
            0
        );
        assert_eq!(
            acacia_http_server_clear_routes(),
            http_status::AlreadyRunning
        );
        assert_eq!(acacia_http_server_stop(), 0);
        assert_eq!(acacia_http_server_clear_routes(), 0);
    })
    .expect("no world is bound");
}

#[tokio::test(flavor = "current_thread")]
async fn probe_copy_and_complete_have_a_stable_frame_contract() {
    let mut app = App::new();
    app.add_plugin(HttpPlugin::new());
    enter_world(&mut app.world, |_| {
        let method = b"POST";
        let template = b"/ffi/{id}";
        let mut route_id = 0u64;
        assert_eq!(
            unsafe {
                acacia_http_server_register_route(
                    method.as_ptr(),
                    method.len() as i32,
                    template.as_ptr(),
                    template.len() as i32,
                    1,
                    &mut route_id,
                )
            },
            0
        );
        assert_ne!(route_id, 0);

        let limits = HttpLimits {
            request_timeout: Duration::from_secs(2),
            ..HttpLimits::default()
        };
        let config = FfiHttpServerConfig {
            limits: ffi_limits(&limits),
            shutdown_grace_ms: 500,
        };
        let bind = b"127.0.0.1:0";
        let mut start = FfiHttpStartInfo::default();
        assert_eq!(
            unsafe {
                acacia_http_server_start(bind.as_ptr(), bind.len() as i32, &config, &mut start)
            },
            0
        );

        let mut address_len = 0u64;
        assert_eq!(
            unsafe { acacia_http_server_bound_address(std::ptr::null_mut(), 0, &mut address_len) },
            0
        );
        let mut address = vec![0u8; address_len as usize];
        assert_eq!(
            unsafe {
                acacia_http_server_bound_address(
                    address.as_mut_ptr(),
                    address.len() as u64,
                    &mut address_len,
                )
            },
            0
        );
        let address: std::net::SocketAddr = String::from_utf8(address).unwrap().parse().unwrap();
        let response_task = tokio::task::spawn_blocking(move || {
            common::request(address, "POST", "/ffi/player-2?mode=test", &[], b"ffi-body")
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        let probe = loop {
            let mut probe = FfiHttpRequestProbe::default();
            let code = unsafe { acacia_http_server_request_probe(&mut probe) };
            if code == 0 {
                break probe;
            }
            assert_eq!(code, http_status::NoRequest);
            assert!(Instant::now() < deadline, "FFI request did not arrive");
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        assert_eq!(probe.generation, start.generation);
        let mut frame = vec![0u8; probe.required_bytes as usize];
        let mut written = 0u64;
        assert_eq!(
            unsafe {
                acacia_http_server_request_copy(
                    probe.generation,
                    probe.request_id,
                    frame.as_mut_ptr(),
                    frame.len() as u64,
                    &mut written,
                )
            },
            0
        );
        assert_eq!(written, frame.len() as u64);
        assert_eq!(&frame[..4], &HTTP_REQUEST_FRAME_MAGIC);
        assert_eq!(
            u16::from_le_bytes(frame[4..6].try_into().unwrap()),
            HTTP_REQUEST_FRAME_V1
        );
        let remaining_ms = u64::from_le_bytes(frame[32..40].try_into().unwrap());
        assert!(remaining_ms > 0 && remaining_ms <= 2_000);
        assert!(
            frame
                .windows(b"/ffi/player-2?mode=test".len())
                .any(|window| { window == b"/ffi/player-2?mode=test" })
        );
        assert!(
            frame
                .windows(b"ffi-body".len())
                .any(|window| window == b"ffi-body")
        );

        let mut header_frame = Vec::new();
        header_frame.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_MAGIC);
        header_frame.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_V1.to_le_bytes());
        header_frame.extend_from_slice(&0u16.to_le_bytes());
        header_frame.extend_from_slice(&0u32.to_le_bytes());
        assert_ne!(
            unsafe {
                acacia_http_server_complete(
                    probe.generation,
                    probe.request_id,
                    StatusCode::OK.as_u16(),
                    header_frame.as_ptr(),
                    header_frame.len() as u64,
                    std::ptr::NonNull::<u8>::dangling().as_ptr(),
                    limits.max_response_body_bytes as u64 + 1,
                )
            },
            0
        );
        let body = b"ffi-response";
        assert_eq!(
            unsafe {
                acacia_http_server_complete(
                    probe.generation,
                    probe.request_id,
                    StatusCode::ACCEPTED.as_u16(),
                    header_frame.as_ptr(),
                    header_frame.len() as u64,
                    body.as_ptr(),
                    body.len() as u64,
                )
            },
            0
        );
        let response = response_task.await.unwrap();
        assert_eq!(response.status, StatusCode::ACCEPTED.as_u16());
        assert_eq!(response.body, b"ffi-response");

        let mut disconnected = TcpStream::connect(address).unwrap();
        disconnected
            .write_all(
                b"POST /ffi/disconnected HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n",
            )
            .unwrap();
        let disconnected_deadline = Instant::now() + Duration::from_secs(2);
        let disconnected_probe = loop {
            let mut probe = FfiHttpRequestProbe::default();
            let code = unsafe { acacia_http_server_request_probe(&mut probe) };
            if code == 0 {
                break probe;
            }
            assert_eq!(code, http_status::NoRequest);
            assert!(
                Instant::now() < disconnected_deadline,
                "disconnected request did not arrive"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        let mut disconnected_frame = vec![0u8; disconnected_probe.required_bytes as usize];
        let mut disconnected_written = 0u64;
        assert_eq!(
            unsafe {
                acacia_http_server_request_copy(
                    disconnected_probe.generation,
                    disconnected_probe.request_id,
                    disconnected_frame.as_mut_ptr(),
                    disconnected_frame.len() as u64,
                    &mut disconnected_written,
                )
            },
            0
        );
        drop(disconnected);

        let abort_deadline = Instant::now() + Duration::from_secs(2);
        let aborted = loop {
            let mut records = [FfiHttpRequestAborted::default(); 4];
            let mut written = 0u64;
            assert_eq!(
                unsafe {
                    acacia_http_server_aborted_drain(
                        records.as_mut_ptr(),
                        records.len() as u64,
                        &mut written,
                    )
                },
                0
            );
            if written != 0 {
                assert_eq!(written, 1);
                break records[0];
            }
            assert!(
                Instant::now() < abort_deadline,
                "disconnect did not emit an abort notification"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        assert_eq!(aborted.generation, disconnected_probe.generation);
        assert_eq!(aborted.request_id, disconnected_probe.request_id);
        let mut written = u64::MAX;
        assert_eq!(
            unsafe { acacia_http_server_aborted_drain(std::ptr::null_mut(), 0, &mut written) },
            0
        );
        assert_eq!(written, 0);

        assert_eq!(acacia_http_server_begin_stop(), 0);
        assert_eq!(acacia_http_server_begin_stop(), 0);
        assert_eq!(acacia_http_server_stop(), 0);
    })
    .expect("no world is bound");
}
