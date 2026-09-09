use super::super::{atexit, register_exit_teardown};

#[test]
fn later_devices_release_before_backend_exit_handlers() {
    const CHILD: &str = "ACACIA_GPU_EXIT_ORDER_CHILD";
    if std::env::var_os(CHILD).is_some() {
        register_exit_teardown(release_first_device);
        // A later device can initialize backend globals after the first device's hook.
        assert_eq!(unsafe { atexit(release_backend) }, 0);
        register_exit_teardown(release_second_device);
        std::process::exit(0);
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "test_helpers::tests::teardown::later_devices_release_before_backend_exit_handlers",
            "--exact",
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

fn release_first_device() {
    eprintln!("gpu-exit-order:first-device");
}

fn release_second_device() {
    eprintln!("gpu-exit-order:second-device");
}

extern "C" fn release_backend() {
    eprintln!("gpu-exit-order:backend");
}
