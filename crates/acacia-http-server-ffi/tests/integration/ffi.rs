use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use acacia_app::engine::{LaunchKey, LaunchValuesState};
use acacia_app::{App, LaunchValues};
use acacia_ecs::{Phase, World};
use acacia_ffi_abi::{Out, out_value};
use acacia_http_server::{
    HTTP_REQUEST_FRAME_MAGIC, HTTP_RESPONSE_HEADER_FRAME_MAGIC, HTTP_RESPONSE_HEADER_FRAME_VERSION, HttpLimits,
    HttpPlugin, HttpServer, HttpServerOptions, RequestAborted, StatusCode,
};
use acacia_http_server_ffi::{
    ACACIA_HTTP_SERVER_ABI, FfiHttpLimits, FfiHttpRequestProbe, FfiHttpServerConfig, FfiHttpStartInfo,
    acacia_http_server_abi, acacia_http_server_aborted_drain, acacia_http_server_begin_stop,
    acacia_http_server_bound_address, acacia_http_server_clear_routes, acacia_http_server_complete,
    acacia_http_server_launch_address, acacia_http_server_register_pump_callback, acacia_http_server_register_route,
    acacia_http_server_request_copy, acacia_http_server_request_probe, acacia_http_server_start,
    acacia_http_server_stats, acacia_http_server_status, acacia_http_server_stop, http_status,
};
use acacia_scripting_core::error_buffer::peek_last_error;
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

/// What `export` wrote to a fresh output, or the status it failed with.
fn written<T: Copy + Default>(export: impl FnOnce(Out<'_, T>) -> u32) -> Result<T, u32> {
    match out_value(export) {
        (0, value) => Ok(value),
        (status, _) => Err(status),
    }
}

/// Starts the server on an ephemeral loopback port.
fn start(config: &FfiHttpServerConfig) -> FfiHttpStartInfo {
    let bind = b"127.0.0.1:0";
    written(|out_info| {
        // SAFETY: `bind` is `bind.len()` readable bytes.
        unsafe { acacia_http_server_start(bind.as_ptr(), bind.len() as i32, Some(config), out_info) }
    })
    .expect("the server starts")
}

/// The next queued request, polled until `deadline`.
fn next_probe(deadline: Instant, missing: &str) -> FfiHttpRequestProbe {
    loop {
        match written(|out| acacia_http_server_request_probe(out)) {
            Ok(probe) => return probe,
            Err(code) => assert_eq!(code, http_status::NoRequest),
        }
        assert!(Instant::now() < deadline, "{missing}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Copies the probed request's frame out of the server.
fn copy_request(probe: &FfiHttpRequestProbe) -> Vec<u8> {
    let mut frame = vec![0u8; probe.required_bytes as usize];
    let copied = written(|out_written| {
        // SAFETY: `frame` is `frame.len()` initialized, writable bytes.
        unsafe {
            acacia_http_server_request_copy(
                probe.generation,
                probe.request_id,
                frame.as_mut_ptr(),
                frame.len() as u64,
                out_written,
            )
        }
    });
    assert_eq!(copied, Ok(frame.len() as u64));
    frame
}

#[test]
fn http_abi_marker_is_locked() {
    assert_eq!(acacia_http_server_abi(), ACACIA_HTTP_SERVER_ABI);
    assert_eq!(std::mem::size_of::<RequestAborted>(), 16);
    assert_eq!(std::mem::align_of::<RequestAborted>(), 8);
    let missing = acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &acacia_http_server_ffi::DOMAIN_FFI_EXPORTS,
    )
    .expect("the HTTP export sources are readable");
    assert!(missing.is_empty(), "unregistered HTTP exports: {missing:?}");
}

extern "C" fn successful_pump() -> u32 {
    let has_server = acacia_scripting_core::ffi::world_ptr::with_world(|world| {
        world.get_resource::<acacia_http_server::HttpServer>().is_some()
    });
    assert_eq!(has_server, Some(true));
    assert!(written(|out| acacia_http_server_stats(out)).is_ok());
    SUCCESSFUL_PUMPS.fetch_add(1, Ordering::SeqCst);
    0
}

extern "C" fn error_pump() -> u32 {
    ERROR_PUMPS.fetch_add(1, Ordering::SeqCst);
    77
}

extern "C" fn no_scope_pump() -> u32 {
    NO_SCOPE_PUMPS.fetch_add(1, Ordering::SeqCst);
    0
}

extern "C" fn destroy_pump() -> u32 {
    let target = FfiEntity(DESTROY_TARGET.load(Ordering::SeqCst));
    assert_eq!(acacia_node_destroy(target), ScriptStatusCode::Ok);
    DESTROY_TARGET_ALIVE_DURING_PUMP.store(acacia_node_is_node(target) == FfiBool::TRUE, Ordering::SeqCst);
    DESTROY_PUMPS.fetch_add(1, Ordering::SeqCst);
    0
}

fn add_managed_http_plugins(app: &mut App) {
    acacia_http_server_ffi::register();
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
fn registered_pump_runs_in_early_update_and_surfaces_fatal_status() {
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
        assert_eq!(acacia_http_server_register_pump_callback(Some(successful_pump)), 0);
    })
    .expect("no world is bound");
    app.update();
    assert_eq!(SUCCESSFUL_PUMPS.load(Ordering::SeqCst), 1);
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());

    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_http_server_register_pump_callback(Some(error_pump)), 0);
    })
    .expect("no world is bound");
    let fatal = app
        .update_guarded()
        .expect_err("a nonzero managed HTTP status must terminate the tick");
    assert!(
        fatal.message.contains("HTTP managed pump returned fatal status 77"),
        "got: {}",
        fatal.message
    );
    assert_eq!(ERROR_PUMPS.load(Ordering::SeqCst), 1);
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(
        &app.world
    ));
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());
    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(&mut app.world);
    assert!(!acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(
        &app.world
    ));

    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_http_server_register_pump_callback(None), 0);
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
    add_managed_http_plugins(&mut app);
    app.world
        .remove_resource::<acacia_scripting_core::ScriptDispatchScope>();

    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_http_server_register_pump_callback(Some(no_scope_pump)), 0);
    })
    .expect("no world is bound");

    app.update();

    assert_eq!(NO_SCOPE_PUMPS.load(Ordering::SeqCst), 0);
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());
}

#[test]
fn managed_http_scope_flushes_successful_destroy() {
    DESTROY_PUMPS.store(0, Ordering::SeqCst);
    DESTROY_TARGET_ALIVE_DURING_PUMP.store(false, Ordering::SeqCst);
    let mut app = App::new();
    add_managed_http_plugins(&mut app);

    let root = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.set_parent(child, root);
    DESTROY_TARGET.store(FfiEntity::from(root).0, Ordering::SeqCst);

    enter_world(&mut app.world, |_| {
        assert_eq!(acacia_http_server_register_pump_callback(Some(destroy_pump)), 0);
    })
    .expect("no world is bound");
    app.update();

    assert_eq!(DESTROY_PUMPS.load(Ordering::SeqCst), 1);
    assert!(DESTROY_TARGET_ALIVE_DURING_PUMP.load(Ordering::SeqCst));
    assert!(!app.world.is_alive(root));
    assert!(!app.world.is_alive(child));
    assert!(acacia_scripting_core::ffi::world_ptr::with_world(|_| ()).is_none());
}

#[test]
fn pump_registration_reports_missing_world_and_plugin() {
    assert_eq!(
        acacia_http_server_register_pump_callback(Some(successful_pump)),
        http_status::WorldUnavailable
    );

    let mut app = App::new();
    enter_world(&mut app.world, |_| {
        assert_eq!(
            acacia_http_server_register_pump_callback(Some(successful_pump)),
            http_status::HttpMissing
        );
    })
    .expect("no world is bound");
}

#[test]
fn registration_admits_server_starts_through_the_managed_play_gate() {
    acacia_http_server_ffi::register();
    let mut app = App::new();
    app.add_plugin(HttpPlugin::new());
    let server = app.world.resource::<HttpServer>().clone();
    let admission =
        acacia_scripting_core::dispatch::enter_managed_play_service_start().expect("service starts are open");
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let starter = std::thread::spawn({
        let server = server.clone();
        move || {
            let result = server.start(HttpServerOptions::new((std::net::Ipv4Addr::LOCALHOST, 0).into()));
            started_tx.send(()).expect("the test waits for the start");
            result
        }
    });

    assert!(
        started_rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "a start must wait for the managed play gate"
    );
    drop(admission);
    starter
        .join()
        .expect("the start thread finishes")
        .expect("the server starts");
    server.stop().expect("the server stops");
}

#[test]
fn ffi_arguments_are_checked_before_the_server_is_reached() {
    let invalid = ScriptStatusCode::InvalidArgument as u32;
    assert_eq!(acacia_http_server_status(Out::null()), invalid);
    assert_eq!(peek_last_error(), "out_status: null pointer");

    let template = b"/ffi";
    // SAFETY: `template` is readable for its length; the null method is
    // rejected before it is read.
    let (status, _) = out_value(|out| unsafe {
        acacia_http_server_register_route(std::ptr::null(), 4, template.as_ptr(), template.len() as i32, 0, out)
    });
    assert_eq!(status, invalid);
    assert_eq!(peek_last_error(), "method: null pointer with length 4");
    // SAFETY: a negative length is rejected before any buffer is read.
    let (status, _) = out_value(|out| unsafe {
        acacia_http_server_register_route(template.as_ptr(), -1, template.as_ptr(), template.len() as i32, 0, out)
    });
    assert_eq!(status, invalid);
    assert_eq!(peek_last_error(), "method length must be positive");

    // SAFETY: the null output is rejected before it is written.
    let (status, _) = out_value(|out| unsafe { acacia_http_server_request_copy(1, 1, std::ptr::null_mut(), 0, out) });
    assert_eq!(status, invalid);
    assert_eq!(peek_last_error(), "output_ptr: null pointer");

    let misaligned = std::ptr::NonNull::<RequestAborted>::dangling()
        .as_ptr()
        .wrapping_byte_add(1);
    // SAFETY: the misaligned output is rejected before it is written.
    let (status, _) = out_value(|out| unsafe { acacia_http_server_aborted_drain(misaligned, 1, out) });
    assert_eq!(status, invalid);
    assert_eq!(peek_last_error(), "output_ptr: misaligned pointer for alignment 8");
}

/// A world with no `HttpServer`, whose launch values hold `listen` as
/// `http.listen` when it is given.
fn launch_world(listen: Option<&str>) -> World {
    let mut values = LaunchValues::default();
    if let Some(listen) = listen {
        LaunchValuesState::of_mut(&mut values).set(LaunchKey::new("http.listen").expect("a valid key"), listen);
    }
    let mut world = World::new();
    world.insert_resource(values);
    world
}

/// Calls the launch address export with `output`, on the bound world.
fn launch_address(output: &mut [u8]) -> Result<u64, u32> {
    written(|out_required| {
        // SAFETY: `output` is `output.len()` writable bytes.
        unsafe { acacia_http_server_launch_address(output.as_mut_ptr(), output.len() as u64, out_required) }
    })
}

#[test]
fn launch_address_copies_the_canonical_text() {
    for (listen, canonical) in [
        ("127.0.0.1:0", "127.0.0.1:0"),
        ("[0:0:0:0:0:0:0:1]:08080", "[::1]:8080"),
    ] {
        enter_world(&mut launch_world(Some(listen)), |_| {
            let required = canonical.len();
            assert_eq!(launch_address(&mut []), Ok(required as u64));

            let mut output = vec![b'#'; required + 2];
            assert_eq!(launch_address(&mut output), Ok(required as u64));
            assert_eq!(&output[..required], canonical.as_bytes());
            assert_eq!(&output[required..], b"##");
        })
        .expect("no world is bound");
    }
}

#[test]
fn launch_address_refuses_a_buffer_too_small_and_leaves_it_alone() {
    enter_world(&mut launch_world(Some("127.0.0.1:0")), |_| {
        let mut output = [b'#'; 10];
        let (status, required) = out_value(|out_required| {
            // SAFETY: `output` is `output.len()` writable bytes.
            unsafe { acacia_http_server_launch_address(output.as_mut_ptr(), output.len() as u64, out_required) }
        });
        assert_eq!(status, http_status::BufferTooSmall);
        assert_eq!(required, 11);
        assert_eq!(output, [b'#'; 10]);
        assert_eq!(peek_last_error(), "address output buffer is too small");
    })
    .expect("no world is bound");
}

#[test]
fn launch_address_is_empty_without_the_key_or_launch_values() {
    for mut world in [launch_world(None), World::new()] {
        enter_world(&mut world, |_| {
            let mut output = [b'#'; 4];
            assert_eq!(launch_address(&mut output), Ok(0));
            assert_eq!(output, [b'#'; 4]);
        })
        .expect("no world is bound");
    }
}

#[test]
fn launch_address_refuses_a_bad_value_without_repeating_it() {
    for listen in ["", "s3cr3t-t0k3n"] {
        enter_world(&mut launch_world(Some(listen)), |_| {
            assert_eq!(
                launch_address(&mut [0; 64]),
                Err(ScriptStatusCode::InvalidArgument as u32)
            );
            assert_eq!(
                peek_last_error(),
                "invalid HTTP server configuration: launch key `http.listen` needs one `<ip>:<port>` address, such \
                 as `127.0.0.1:0` or `[::1]:8080`"
            );
        })
        .expect("no world is bound");
    }
}

#[test]
fn launch_address_needs_a_world_and_a_place_for_the_length() {
    assert_eq!(launch_address(&mut []), Err(http_status::WorldUnavailable));
    assert_eq!(peek_last_error(), "world pointer is unavailable or already borrowed");

    enter_world(&mut launch_world(Some("127.0.0.1:0")), |_| {
        // SAFETY: an empty output is never written.
        let status = unsafe { acacia_http_server_launch_address(std::ptr::null_mut(), 0, Out::null()) };
        assert_eq!(status, ScriptStatusCode::InvalidArgument as u32);
        assert_eq!(peek_last_error(), "out_required: null pointer");

        // SAFETY: the null output is rejected before it is written.
        let (status, _) = out_value(|out_required| unsafe {
            acacia_http_server_launch_address(std::ptr::null_mut(), 4, out_required)
        });
        assert_eq!(status, ScriptStatusCode::InvalidArgument as u32);
        assert_eq!(peek_last_error(), "output_ptr: null pointer with length 4");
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
        start(&config);
        assert_eq!(acacia_http_server_clear_routes(), http_status::AlreadyRunning);
        assert_eq!(acacia_http_server_stop(), 0);
        assert_eq!(acacia_http_server_clear_routes(), 0);
    })
    .expect("no world is bound");
}

#[test]
fn probe_copy_and_complete_have_a_stable_frame_contract() {
    let mut app = App::new();
    app.add_plugin(HttpPlugin::new());
    enter_world(&mut app.world, |_| {
        let method = b"POST";
        let template = b"/ffi/{id}";
        let route_id = written(|out_route_id| {
            // SAFETY: `method` and `template` are readable for their lengths.
            unsafe {
                acacia_http_server_register_route(
                    method.as_ptr(),
                    method.len() as i32,
                    template.as_ptr(),
                    template.len() as i32,
                    1,
                    out_route_id,
                )
            }
        });
        assert_ne!(route_id, Ok(0));

        let limits = HttpLimits {
            request_timeout: Duration::from_secs(2),
            ..HttpLimits::default()
        };
        let config = FfiHttpServerConfig {
            limits: ffi_limits(&limits),
            shutdown_grace_ms: 500,
        };
        let start = start(&config);

        let address_len = written(|out_required| {
            // SAFETY: an empty output is never written.
            unsafe { acacia_http_server_bound_address(std::ptr::null_mut(), 0, out_required) }
        })
        .unwrap();
        let mut address = vec![0u8; address_len as usize];
        let required = written(|out_required| {
            // SAFETY: `address` is `address.len()` writable bytes.
            unsafe { acacia_http_server_bound_address(address.as_mut_ptr(), address.len() as u64, out_required) }
        });
        assert_eq!(required, Ok(address_len));
        let address: std::net::SocketAddr = String::from_utf8(address).unwrap().parse().unwrap();
        let response_task =
            std::thread::spawn(move || common::request(address, "POST", "/ffi/player-2?mode=test", &[], b"ffi-body"));

        let deadline = Instant::now() + Duration::from_secs(2);
        let probe = next_probe(deadline, "FFI request did not arrive");
        assert_eq!(probe.generation, start.generation);
        let frame = copy_request(&probe);
        assert_eq!(&frame[..4], &HTTP_REQUEST_FRAME_MAGIC);
        let remaining_ms = u64::from_le_bytes(frame[32..40].try_into().unwrap());
        assert!(remaining_ms > 0 && remaining_ms <= 2_000);
        assert!(
            frame
                .windows(b"/ffi/player-2?mode=test".len())
                .any(|window| { window == b"/ffi/player-2?mode=test" })
        );
        assert!(frame.windows(b"ffi-body".len()).any(|window| window == b"ffi-body"));

        let mut header_frame = Vec::new();
        header_frame.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_MAGIC);
        header_frame.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_VERSION.to_le_bytes());
        header_frame.extend_from_slice(&0u16.to_le_bytes());
        header_frame.extend_from_slice(&0u32.to_le_bytes());
        // SAFETY: `header_frame` is readable for its length, and the body
        // length is over the bound, so the dangling body is never read.
        let oversized = unsafe {
            acacia_http_server_complete(
                probe.generation,
                probe.request_id,
                StatusCode::OK.as_u16(),
                header_frame.as_ptr(),
                header_frame.len() as u64,
                std::ptr::NonNull::<u8>::dangling().as_ptr(),
                limits.max_response_body_bytes as u64 + 1,
            )
        };
        assert_ne!(oversized, 0);
        let body = b"ffi-response";
        // SAFETY: `header_frame` and `body` are readable for their lengths.
        let completed = unsafe {
            acacia_http_server_complete(
                probe.generation,
                probe.request_id,
                StatusCode::ACCEPTED.as_u16(),
                header_frame.as_ptr(),
                header_frame.len() as u64,
                body.as_ptr(),
                body.len() as u64,
            )
        };
        assert_eq!(completed, 0);
        let response = response_task.join().unwrap();
        assert_eq!(response.status, StatusCode::ACCEPTED.as_u16());
        assert_eq!(response.body, b"ffi-response");

        let mut disconnected = TcpStream::connect(address).unwrap();
        disconnected
            .write_all(b"POST /ffi/disconnected HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        let disconnected_deadline = Instant::now() + Duration::from_secs(2);
        let disconnected_probe = next_probe(disconnected_deadline, "disconnected request did not arrive");
        copy_request(&disconnected_probe);
        drop(disconnected);

        let abort_deadline = Instant::now() + Duration::from_secs(2);
        let aborted = loop {
            let mut records = [RequestAborted::default(); 4];
            let drained = written(|out_written| {
                // SAFETY: `records` is `records.len()` initialized, writable
                // records.
                unsafe { acacia_http_server_aborted_drain(records.as_mut_ptr(), records.len() as u64, out_written) }
            })
            .unwrap();
            if drained != 0 {
                assert_eq!(drained, 1);
                break records[0];
            }
            assert!(
                Instant::now() < abort_deadline,
                "disconnect did not emit an abort notification"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(aborted.generation, disconnected_probe.generation);
        assert_eq!(aborted.request_id, disconnected_probe.request_id);
        let drained = written(|out_written| {
            // SAFETY: an empty output is never written.
            unsafe { acacia_http_server_aborted_drain(std::ptr::null_mut(), 0, out_written) }
        });
        assert_eq!(drained, Ok(0));

        assert_eq!(acacia_http_server_begin_stop(), 0);
        assert_eq!(acacia_http_server_begin_stop(), 0);
        assert_eq!(acacia_http_server_stop(), 0);
    })
    .expect("no world is bound");
}
