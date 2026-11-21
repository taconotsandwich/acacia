use super::{atexit, register_exit_teardown, track_gpu_test_thread};

#[test]
fn later_devices_release_before_backend_exit_handlers() {
    const CHILD: &str = "ACACIA_GPU_EXIT_ORDER_CHILD";
    if std::env::var_os(CHILD).is_some() {
        register_exit_teardown(release_first_device);
        // A later device can initialize backend globals after the first device's hook.
        register_backend_exit();
        register_exit_teardown(release_second_device);
        // Return through the harness so Windows runs the CRT exit handlers.
        return;
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "later_devices_release_before_backend_exit_handlers",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let order: Vec<_> = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("gpu-exit-order:"))
        .collect();
    assert_eq!(order, ["first-device", "second-device", "backend"]);
}

#[test]
fn cached_devices_release_before_lazily_initialized_backend_state() {
    const CHILD: &str = "ACACIA_GPU_LAZY_EXIT_ORDER_CHILD";
    if std::env::var_os(CHILD).is_some() {
        std::thread::spawn(|| register_exit_teardown(release_first_device))
            .join()
            .unwrap();
        // A later test reuses that device and initializes backend state only
        // after the cache lookup. There is no new device-registration callback.
        std::thread::spawn(|| {
            track_gpu_test_thread();
            register_backend_exit();
        })
        .join()
        .unwrap();
        return;
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "cached_devices_release_before_lazily_initialized_backend_state",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let order: Vec<_> = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("gpu-exit-order:"))
        .collect();
    assert_eq!(order, ["first-device", "backend"]);
}

#[test]
fn backend_exit_handlers_run_after_the_child_harness_returns() {
    const CHILD: &str = "ACACIA_GPU_CRT_EXIT_CHILD";
    if std::env::var_os(CHILD).is_some() {
        register_backend_exit();
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "backend_exit_handlers_run_after_the_child_harness_returns",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("gpu-exit-order:backend")
    );
}

fn release_first_device() {
    eprintln!("gpu-exit-order:first-device");
}

fn register_backend_exit() {
    // SAFETY: the callback is process-wide, has no captures, and only prints a marker.
    assert_eq!(unsafe { atexit(release_backend) }, 0);
}

fn release_second_device() {
    eprintln!("gpu-exit-order:second-device");
}

extern "C" fn release_backend() {
    eprintln!("gpu-exit-order:backend");
}
