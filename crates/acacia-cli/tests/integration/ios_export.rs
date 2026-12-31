use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use acacia_build::{BuildProfile, TargetPlatform, bundle};
use plist::Value as PlistValue;

use super::{export_support, support};

const XCODE_ASSEMBLY_TIMEOUT: Duration = Duration::from_secs(600);
const DEVICE_RUN_TIMEOUT: Duration = Duration::from_secs(180);

const EXPECTED_BUNDLE_ID: &str = "com.acacia.sample-2d-minimal";

const EXPECTED_DATA_FILES: [&str; 4] = [
    "data/catalog.bin",
    "data/groups/default.group",
    "data/runtime.bin",
    "data/worlds/main.bin",
];

#[test]
#[ignore = "requires macOS + Xcode + booted iOS Simulator (ACACIA_ACCEPTANCE_IOS_DEVICE_ID); runs in ios.cli-export"]
fn ios_export_launches_and_renders_on_simulator() {
    let cargo_lock = export_support::CargoLockSnapshot::capture(&support::workspace_root());
    support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));

    let name = export_support::sample_project_name();

    // 1. Validate shipped `--target ios` device Xcode bundle emission.
    let (_device_staged, device_project) = export_support::stage_sample_2d(
        "ios-cli-export-device",
        &["acacia-window", "acacia-platform-build", "acacia-platform-ios"],
    );
    let device_logs = device_project.join("logs");
    fs::create_dir_all(&device_logs).expect("create iOS device export log dir");
    let device_build_logs =
        export_support::run_acacia_build(&device_project, &["--target", "ios", "--profile", "dev"], &device_logs);
    assert!(
        device_build_logs.contains("bundled iOS Xcode project"),
        "unexpected acacia iOS build output\n{device_build_logs}"
    );
    let device_bundle_dir = device_project
        .join("builds/client")
        .join(TargetPlatform::Ios.package_token())
        .join(BuildProfile::Dev.cargo_profile())
        .join("bundle")
        .join(format!("{name}-ios"));
    validate_xcode_project(&device_bundle_dir, name, "iphoneos");

    // 2. Build `--target ios-sim`, assemble the `.app`, and launch/observe on Simulator.
    let (sim_staged, sim_project) = export_support::stage_sample_2d(
        "ios-cli-export-sim",
        &["acacia-window", "acacia-platform-build", "acacia-platform-ios-sim"],
    );
    let sim_logs = sim_staged.path().join("logs");
    fs::create_dir_all(&sim_logs).expect("create iOS simulator export log dir");
    let sim_build_logs =
        export_support::run_acacia_build(&sim_project, &["--target", "ios-sim", "--profile", "dev"], &sim_logs);
    assert!(
        sim_build_logs.contains("bundled iOS Simulator Xcode project"),
        "unexpected acacia iOS Simulator build output\n{sim_build_logs}"
    );
    let sim_bundle_dir = sim_project
        .join("builds/client")
        .join(TargetPlatform::IosSimulator.package_token())
        .join(BuildProfile::Dev.cargo_profile())
        .join("bundle")
        .join(format!("{name}-ios"));
    validate_xcode_project(&sim_bundle_dir, name, "iphonesimulator");

    let app_bundle = bundle::assemble_mobile_application(
        &sim_bundle_dir,
        name,
        TargetPlatform::IosSimulator,
        BuildProfile::Dev,
        Some(Instant::now() + XCODE_ASSEMBLY_TIMEOUT),
        &|| false,
    )
    .unwrap_or_else(|error| panic!("assemble iOS Simulator .app at {}: {error}", sim_bundle_dir.display()));

    validate_assembled_app(&app_bundle, name, &sim_bundle_dir);

    let runner = resolve_target_device_runner();
    let device_log = sim_logs.join("ios-simulator.log");
    let mut command = Command::new(&runner);
    command
        .arg("ios-sim")
        .arg("--app")
        .arg(&app_bundle)
        .arg("--bundle-id")
        .arg(EXPECTED_BUNDLE_ID)
        .arg("--app-name")
        .arg(name)
        .arg("--timeout-secs")
        .arg("120")
        .arg("--log-out")
        .arg(&device_log);

    let deadline = Instant::now() + DEVICE_RUN_TIMEOUT;
    let output =
        acacia_process_supervisor::run_captured(&mut command, "target-device-runner", Some(deadline), &|| false, &[])
            .unwrap_or_else(|error| panic!("run target-device-runner ios-sim: {error}"));
    assert!(
        output.status.success(),
        "target-device-runner ios-sim failed ({}):\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let captured =
        fs::read_to_string(&device_log).unwrap_or_else(|error| panic!("read {}: {error}", device_log.display()));
    assert!(
        captured.contains(&format!("starting Acacia project '{name}'")),
        "missing startup banner in iOS logs\n{captured}"
    );
    assert!(
        captured.contains("graphics backend:"),
        "missing graphics backend in iOS logs\n{captured}"
    );
    assert!(
        captured.contains("loaded startup node ") && captured.contains("from assets/worlds/main.acacia"),
        "missing startup world log in iOS logs\n{captured}"
    );
    assert!(
        captured.contains("frame schedule complete") && captured.contains("renders=1"),
        "missing rendered frame trace in iOS logs\n{captured}"
    );

    cargo_lock.assert_unchanged();
}

fn validate_xcode_project(project_dir: &Path, name: &str, expected_sdkroot: &str) {
    let pbxproj_rel = format!("{name}.xcodeproj/project.pbxproj");
    for required in [
        pbxproj_rel.as_str(),
        "App/Info.plist",
        "Sources/main.m",
        "Libraries/libacacia_runtime.a",
        "data/catalog.bin",
        "data/groups/default.group",
        "data/runtime.bin",
        "data/worlds/main.bin",
    ] {
        assert!(
            project_dir.join(required).is_file(),
            "missing exported iOS project file `{required}` under {}",
            project_dir.display()
        );
    }

    let pbxproj = read_string(&project_dir.join(pbxproj_rel));
    assert!(
        pbxproj.contains(&format!("SDKROOT = {expected_sdkroot};")),
        "unexpected SDKROOT in project.pbxproj (expected {expected_sdkroot})"
    );
    assert!(
        pbxproj.contains("libacacia_runtime.a"),
        "project.pbxproj missing libacacia_runtime.a force_load"
    );

    let info_plist = parse_plist_dict(&project_dir.join("App/Info.plist"));
    assert_eq!(
        info_plist.get("CFBundleExecutable").and_then(PlistValue::as_string),
        Some(name)
    );
    assert_eq!(
        info_plist.get("CFBundleIdentifier").and_then(PlistValue::as_string),
        Some(EXPECTED_BUNDLE_ID)
    );
}

fn validate_assembled_app(app_bundle: &Path, name: &str, staged_project: &Path) {
    let executable = app_bundle.join(name);
    assert!(
        executable.is_file(),
        "assembled iOS app missing executable {}",
        executable.display()
    );
    let info = parse_plist_dict(&app_bundle.join("Info.plist"));
    assert_eq!(
        info.get("CFBundleExecutable").and_then(PlistValue::as_string),
        Some(name)
    );
    assert_eq!(
        info.get("CFBundleIdentifier").and_then(PlistValue::as_string),
        Some(EXPECTED_BUNDLE_ID)
    );
    for rel in EXPECTED_DATA_FILES {
        let bundled = app_bundle.join(rel);
        let staged = staged_project.join(rel);
        assert!(
            bundled.is_file(),
            "assembled iOS .app missing `{rel}` under {}",
            app_bundle.display()
        );
        assert_eq!(
            fs::read(&bundled).expect("read app data file"),
            fs::read(&staged).expect("read staged data file"),
            "assembled iOS .app data file `{rel}` differs from staged bundle"
        );
    }
}

fn parse_plist_dict(path: &Path) -> plist::Dictionary {
    PlistValue::from_file(path)
        .unwrap_or_else(|error| panic!("parse plist {}: {error}", path.display()))
        .into_dictionary()
        .unwrap_or_else(|| panic!("plist {} must be a dictionary", path.display()))
}

fn resolve_target_device_runner() -> PathBuf {
    let raw = std::env::var_os("ACACIA_TARGET_DEVICE_RUNNER_PATH")
        .expect("ACACIA_TARGET_DEVICE_RUNNER_PATH must point to acacia-target-device-runner");
    let path = PathBuf::from(raw);
    assert!(
        path.is_file(),
        "ACACIA_TARGET_DEVICE_RUNNER_PATH {} does not exist",
        path.display()
    );
    path
}

fn read_string(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}
