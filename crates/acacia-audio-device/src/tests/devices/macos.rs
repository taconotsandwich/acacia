use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::AudioDevices;

struct Aggregate(Child);

impl Drop for Aggregate {
    fn drop(&mut self) {
        // Closing stdin also releases readLine if writing fails. Let Swift run
        // its deferred destruction, including when a Rust assertion unwinds.
        if let Some(mut input) = self.0.stdin.take() {
            let _ = input.write_all(b"\n");
        }
        let _ = self.0.wait();
    }
}

fn wait_for(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "CoreAudio notification did not arrive before polling"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "creates an owned temporary CoreAudio aggregate device; requires the Swift toolchain"]
fn coreaudio_notifications_report_addition_and_removal_before_polling() {
    let mut devices = AudioDevices::new();
    devices.watch(Duration::from_secs(120)).unwrap();
    wait_for(|| devices.generation() != 0);
    devices.take_change().unwrap();
    let default_input = devices.default_input().map(|device| device.id);
    let default_output = devices.default_output().map(|device| device.id);
    let name = format!("Acacia device notification test {}", uuid::Uuid::new_v4());
    let cache = std::env::temp_dir().join("acacia-device-notification-swift");
    let child = Command::new("swift")
        .args([
            "-e",
            include_str!("../../../tests/fixtures/device-notifications/macos.swift"),
        ])
        .env("ACACIA_DEVICE_NOTIFICATION_TEST_NAME", &name)
        .env("CLANG_MODULE_CACHE_PATH", &cache)
        .env("SWIFT_MODULECACHE_PATH", &cache)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut aggregate = Aggregate(child);
    let mut ready = String::new();
    BufReader::new(aggregate.0.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(
        ready.trim(),
        "ready",
        "aggregate fixture failed before creating its owned device"
    );
    wait_for(|| devices.list().iter().any(|device| device.name == name));
    let change = devices.take_change().unwrap();
    assert!(change.added().any(|device| device.name == name));
    assert_eq!(
        devices.default_input().map(|device| device.id),
        default_input
    );
    assert_eq!(
        devices.default_output().map(|device| device.id),
        default_output
    );

    drop(aggregate);
    wait_for(|| devices.list().iter().all(|device| device.name != name));
    let change = devices.take_change().unwrap();
    assert!(change.removed().any(|device| device.name == name));
    devices.unwatch();
    assert!(!devices.is_watching());
    assert!(
        AudioDevices::enumerate()
            .unwrap()
            .iter()
            .all(|device| device.name != name)
    );
}
