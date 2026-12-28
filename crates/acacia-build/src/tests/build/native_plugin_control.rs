use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn native_plugin_lock_wait_honors_cancellation_and_deadline() {
    for cancel in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let first = acquire_native_plugin_build_lock(dir.path(), "host", "debug", None, &|| false).unwrap();
        let path = dir.path().to_path_buf();
        let signal = Arc::new(AtomicBool::new(false));
        let worker_signal = signal.clone();
        let (send, receive) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let result = acquire_native_plugin_build_lock(
                &path,
                "host",
                "debug",
                Some(Instant::now() + Duration::from_millis(200)),
                &|| worker_signal.load(Ordering::Acquire),
            );
            send.send(result).unwrap();
        });
        if cancel {
            signal.store(true, Ordering::Release);
        }
        let result = receive.recv_timeout(Duration::from_secs(2));
        drop(first);
        worker.join().unwrap();
        let BuildError::Process(error) = result.expect("lock wait must be bounded").unwrap_err() else {
            panic!("lost typed cancellation")
        };
        assert_eq!(
            error.kind,
            if cancel {
                ProcessRunErrorKind::Canceled
            } else {
                ProcessRunErrorKind::Deadline
            }
        );
        assert!(error.cleanup_complete);
        acquire_native_plugin_build_lock(dir.path(), "host", "debug", None, &|| false).unwrap();
    }
}

#[test]
fn native_plugin_build_cancels_a_blocked_build_script() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = dir.path().join("plugin");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::write(
        dir.path().join("cancel-probe.acaprj"),
        "[project]\n[engine.packages]\nenabled=[]\n[native_plugins]\nprobe={path='plugin', importers=false}\n",
    )
    .unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        "[package]\nname='cancel-probe'\nversion='0.1.0'\nedition='2021'\n[lib]\ncrate-type=['cdylib']\n",
    )
    .unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "pub fn probe() {}\n").unwrap();
    std::fs::write(plugin.join("build.rs"), "fn main() { std::fs::write(\"started\", \"ready\").unwrap(); std::thread::sleep(std::time::Duration::from_secs(30)); }\n").unwrap();
    acacia_project::cargo_workspace::write_default(dir.path(), &["plugin"]).unwrap();
    let mut ctx = BuildContext::new(
        dir.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    ctx.process_cancellation = Some(canceled.clone());
    let marker = plugin.join("started");
    let started = marker.clone();
    let build_finished = finished.clone();
    let thread = std::thread::spawn(move || {
        while !started.exists() && !build_finished.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(10));
        }
        if started.exists() {
            canceled.store(true, Ordering::Release);
        }
    });
    let result = native_plugins::step_build_native_plugins(&mut ctx);
    finished.store(true, Ordering::Release);
    thread.join().unwrap();
    assert!(marker.exists(), "build script did not start: {result:?}");
    let BuildError::Process(error) = result.unwrap_err() else {
        panic!("lost typed cancellation")
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Canceled);
    assert!(error.cleanup_complete, "{error}");
    assert!(ctx.native_plugin_outputs.is_empty());
    std::fs::remove_file(plugin.join("build.rs")).unwrap();
    ctx.process_cancellation = None;
    native_plugins::step_build_native_plugins(&mut ctx).unwrap();
    assert_eq!(ctx.native_plugin_outputs.len(), 1);
}
