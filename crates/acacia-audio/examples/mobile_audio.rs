use std::{fs::OpenOptions, path::Path, process::Command};

fn device_lock(destination: &Path, preparing: bool, ios: bool) -> acacia_file_lock::FileLock {
    let device = if preparing {
        std::env::var(if ios {
            "ACACIA_BENCH_IOS_SIMULATOR"
        } else {
            "ACACIA_BENCH_ANDROID_SERIAL"
        })
        .expect("select an explicitly owned simulator or emulator")
    } else {
        let metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(destination.join("device.json")).unwrap())
                .unwrap();
        metadata["device"]
            .as_str()
            .expect("prepared device identity")
            .to_owned()
    };
    let key = device
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let directory = std::env::temp_dir().join("acacia-test-device-leases");
    std::fs::create_dir_all(&directory).unwrap();
    let platform = if ios { "ios-simulator" } else { "android" };
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(format!("{platform}-{key}.lock")))
        .unwrap();
    acacia_file_lock::FileLock::try_lock(file)
        .expect("the explicitly owned mobile device must be available for this benchmark")
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let (driver, destination, preparing, platform) = match args.as_slice() {
        [action, root, destination, platform] if action == "prepare" => (
            Path::new(root).join("crates/acacia-audio/tests/fixtures/mobile-benchmark.ts"),
            Path::new(destination),
            true,
            platform.as_str(),
        ),
        [action, destination, platform] if action == "run" => (
            Path::new(destination).join("mobile-benchmark.ts"),
            Path::new(destination),
            false,
            platform.as_str(),
        ),
        _ => panic!("expected prepare ROOT DEST ios|android or run DEST ios|android"),
    };
    let ios = match platform {
        "ios" => true,
        "android" => false,
        _ => panic!("unknown mobile benchmark platform: {platform}"),
    };
    let _lease = device_lock(destination, preparing, ios);
    let status = Command::new("node")
        .arg(driver)
        .args(&args)
        .status()
        .expect("start the prepared mobile benchmark driver");
    assert!(status.success(), "mobile benchmark driver failed: {status}");
}
