//! `acacia run` -- build a project for a target, deploy it to a connected
//! device/emulator, and launch it.
//!
//! Android assembles the debug APK from the Gradle project that `acacia build
//! --target android` emits, installs it over `adb`, and starts the
//! `NativeActivity`. iOS Simulator builds the generated Xcode project, installs
//! the `.app` with `simctl`, and launches it. Other targets return a clear "not
//! supported yet" error so the command surface can grow one platform at a time.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use acacia_build::bundle::{resolve_android_sdk, sanitize_identifier};
use acacia_build::cmd_build;
use acacia_build::{BuildContext, BuildProfile, BuildRole, TargetPlatform};

use acacia_project::manifest::ProjectManifest;

use crate::error::RunError as CliError;

pub fn cmd_run(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    smoke_seconds: Option<u64>,
) -> Result<(), CliError> {
    let smoke = smoke_duration(smoke_seconds)?;
    match target {
        TargetPlatform::Android => run_android(project_dir, profile, smoke),
        TargetPlatform::IosSimulator => run_ios_simulator(project_dir, profile, smoke),
        other => Err(CliError::Other(format!(
            "`acacia run` does not support target `{}` yet (Android and iOS Simulator only)",
            other.as_str()
        ))),
    }
}

pub fn cmd_run_server(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
) -> Result<(), CliError> {
    if !target.supports_server_build() {
        return Err(CliError::Other(format!(
            "target '{}' does not support dedicated servers",
            target.package_token()
        )));
    }
    if !server_target_runs_on_host(target) {
        let target_arch = target.architecture();
        return Err(CliError::Other(format!(
            "cannot run server target '{}' ({target_arch}) on this {} host; use `acacia build --server --target {}` for cross-platform builds",
            target.package_token(),
            std::env::consts::ARCH,
            target.package_token()
        )));
    }

    cmd_build(project_dir, profile, target, BuildRole::Server).map_err(CliError::from)?;
    let ctx = BuildContext::new_server(project_dir, profile, target)?;
    let executable = ctx.linked_executable_path().ok_or_else(|| {
        CliError::Other(format!(
            "server executable is unavailable for target '{}'",
            target.package_token()
        ))
    })?;
    if !executable.is_file() {
        return Err(CliError::Other(format!(
            "server executable was not staged at {}",
            executable.display()
        )));
    }

    eprintln!("running server: {}", executable.display());
    let working_dir = executable.parent().ok_or_else(|| {
        CliError::Other(format!(
            "server executable has no working directory: {}",
            executable.display()
        ))
    })?;
    let status = Command::new(&executable)
        .current_dir(working_dir)
        .status()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to run server executable {}: {err}",
                executable.display()
            ))
        })?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "server exited with status {status}"
        )));
    }
    Ok(())
}

fn server_target_runs_on_host(target: TargetPlatform) -> bool {
    target.supports_server_build() && target.is_native_host()
}

fn smoke_duration(smoke_seconds: Option<u64>) -> Result<Option<Duration>, CliError> {
    smoke_seconds
        .map(|seconds| {
            if seconds == 0 {
                Err(CliError::Other(
                    "--smoke-seconds must be at least 1".to_string(),
                ))
            } else {
                Ok(Duration::from_secs(seconds))
            }
        })
        .transpose()
}

fn run_android(
    project_dir: &Path,
    profile: BuildProfile,
    smoke: Option<Duration>,
) -> Result<(), CliError> {
    // 1. Build: emits the Gradle project, native `.so`, packed data, and the
    //    asset-extraction manifest. Android is a client target, so never a server build.
    cmd_build(
        project_dir,
        profile,
        TargetPlatform::Android,
        BuildRole::Client,
    )
    .map_err(CliError::from)?;

    let manifest = ProjectManifest::load(project_dir)?;
    let app_name = manifest.project.name.clone();
    let app_id = format!("com.acacia.{}", sanitize_identifier(&app_name));

    // 2. Locate the emitted Gradle project. Mirrors `BuildContext::new` +
    //    `bundle_android`: build/<target>/<profile>/bundle/<name>-android.
    let gradle_project = project_dir
        .join("build")
        .join(TargetPlatform::Android.as_str())
        .join(profile.cargo_profile())
        .join("bundle")
        .join(format!("{app_name}-android"));
    if !gradle_project.join("settings.gradle").exists() {
        return Err(CliError::Other(format!(
            "expected an Android Gradle project at {} but found none",
            gradle_project.display()
        )));
    }

    // 3. Assemble the debug APK. Host Gradle drives the AGP project directly.
    let apk = assemble_debug_apk(&gradle_project)?;
    eprintln!("assembled APK: {}", apk.display());

    // 4. Deploy to the connected device/emulator and launch the NativeActivity.
    let adb = resolve_adb()?;
    let serial = select_device(&adb)?;
    adb_install(&adb, serial.as_deref(), &apk)?;
    if smoke.is_some() {
        let _ = adb_logcat_clear(&adb, serial.as_deref());
    }
    adb_launch(&adb, serial.as_deref(), &app_id)?;

    eprintln!("launched {app_id}/android.app.NativeActivity");
    if let Some(duration) = smoke {
        android_smoke(&adb, serial.as_deref(), &app_id, duration)?;
    } else {
        eprintln!("  tail logs with: adb logcat -s acacia");
    }
    Ok(())
}

/// Run `gradle assembleDebug` against the emitted project and return the path to
/// the produced APK.
fn assemble_debug_apk(gradle_project: &Path) -> Result<PathBuf, CliError> {
    let gradle = resolve_gradle()?;
    eprintln!("assembling debug APK with {}...", gradle.display());

    let mut cmd = Command::new(&gradle);
    cmd.arg("-p")
        .arg(gradle_project)
        .arg("assembleDebug")
        .arg("--no-daemon")
        .arg("--console=plain");
    if let Some(java_home) = resolve_java_home() {
        cmd.env("JAVA_HOME", java_home);
    }

    let status = cmd.status().map_err(|err| {
        CliError::Other(format!(
            "failed to launch Gradle at {}: {err}",
            gradle.display()
        ))
    })?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "gradle assembleDebug failed with status {status}"
        )));
    }

    let apk_dir = gradle_project.join("app/build/outputs/apk/debug");
    find_apk(&apk_dir).ok_or_else(|| {
        CliError::Other(format!(
            "gradle reported success but no APK was found under {}",
            apk_dir.display()
        ))
    })
}

/// Find the single debug APK Gradle wrote (named `app-debug.apk`, but matched by
/// extension to stay robust against module/variant renames).
fn find_apk(dir: &Path) -> Option<PathBuf> {
    let preferred = dir.join("app-debug.apk");
    if preferred.exists() {
        return Some(preferred);
    }
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let path = entry.path();
            (path.extension().and_then(|e| e.to_str()) == Some("apk")).then_some(path)
        })
}

/// Resolve the Gradle executable: `ACACIA_GRADLE` override, else `gradle` on PATH.
/// (`bundle_android` emits a plain AGP project that the host Gradle drives, so no
/// wrapper is generated.)
fn resolve_gradle() -> Result<PathBuf, CliError> {
    if let Some(value) = std::env::var_os("ACACIA_GRADLE") {
        let path = PathBuf::from(value);
        if path.exists() {
            return Ok(path);
        }
    }
    if which("gradle").is_some() {
        return Ok(PathBuf::from("gradle"));
    }
    Err(CliError::Other(
        "could not find `gradle` on PATH; install Gradle or set ACACIA_GRADLE".to_string(),
    ))
}

/// Resolve a JDK home for Gradle. Respects an already-set `JAVA_HOME`, otherwise
/// asks macOS's `java_home` helper. Returns `None` when neither is available, in
/// which case Gradle is left to find a JDK on its own and report its own error.
fn resolve_java_home() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("JAVA_HOME") {
        let path = PathBuf::from(value);
        if path.exists() {
            return Some(path);
        }
    }
    let output = Command::new("/usr/libexec/java_home").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    path.exists().then_some(path)
}

/// Resolve `adb`: SDK `platform-tools/adb` first, then `adb` on PATH.
fn resolve_adb() -> Result<PathBuf, CliError> {
    if let Some(sdk) = resolve_android_sdk() {
        let adb = sdk.join("platform-tools/adb");
        if adb.exists() {
            return Ok(adb);
        }
    }
    if which("adb").is_some() {
        return Ok(PathBuf::from("adb"));
    }
    Err(CliError::Other(
        "could not find `adb`; install Android platform-tools or set ANDROID_HOME".to_string(),
    ))
}

/// Pick the device to deploy to. Returns `Some(serial)` when more than one
/// device is attached (so callers pass `-s <serial>`), `None` for exactly one
/// (adb's implicit default). Errors when nothing is connected.
fn select_device(adb: &Path) -> Result<Option<String>, CliError> {
    let output = Command::new(adb)
        .arg("devices")
        .output()
        .map_err(|err| CliError::Other(format!("failed to run `adb devices`: {err}")))?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "`adb devices` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    // Skip the "List of devices attached" header; keep lines in the `device`
    // state (ignoring `offline` / `unauthorized`).
    let ready: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let serial = cols.next()?;
            (cols.next() == Some("device")).then(|| serial.to_string())
        })
        .collect();

    match ready.len() {
        0 => Err(CliError::Other(
            "no Android device or emulator is connected (`adb devices` is empty); \
             start an emulator or plug in a device"
                .to_string(),
        )),
        1 => Ok(None),
        _ => {
            eprintln!("multiple devices connected, deploying to {}", ready[0]);
            Ok(Some(ready[0].clone()))
        }
    }
}

fn adb_install(adb: &Path, serial: Option<&str>, apk: &Path) -> Result<(), CliError> {
    eprintln!("installing {}...", apk.display());
    let mut cmd = Command::new(adb);
    if let Some(serial) = serial {
        cmd.arg("-s").arg(serial);
    }
    cmd.arg("install").arg("-r").arg(apk);
    run_adb_step(cmd, "adb install")
}

fn adb_launch(adb: &Path, serial: Option<&str>, app_id: &str) -> Result<(), CliError> {
    let mut cmd = Command::new(adb);
    if let Some(serial) = serial {
        cmd.arg("-s").arg(serial);
    }
    cmd.arg("shell")
        .arg("am")
        .arg("start")
        .arg("-W")
        .arg("-n")
        .arg(format!("{app_id}/android.app.NativeActivity"));

    // `am start` exits 0 even when the activity never launches (e.g. "Error
    // type 3 / Activity class {...} does not exist"); the failure surfaces only
    // as an `Error:`/`Error type` line in its output. `-W` makes it wait for the
    // launch and print a `Status:`/`Error:` block, which we scan -- trusting the
    // exit code alone would report a successful launch when nothing started.
    let output = cmd
        .output()
        .map_err(|err| CliError::Other(format!("failed to run `adb shell am start`: {err}")))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let launch_failed = !output.status.success()
        || stdout.contains("Error:")
        || stdout.contains("Error type")
        || stderr.contains("Error:")
        || stderr.contains("Error type");
    if launch_failed {
        let detail = stderr.trim();
        let detail = if detail.is_empty() {
            stdout.trim()
        } else {
            detail
        };
        return Err(CliError::Other(format!(
            "`adb shell am start` failed to launch {app_id}/android.app.NativeActivity: {detail}"
        )));
    }
    Ok(())
}

fn run_adb_step(mut cmd: Command, label: &str) -> Result<(), CliError> {
    let status = cmd
        .status()
        .map_err(|err| CliError::Other(format!("failed to run `{label}`: {err}")))?;
    if !status.success() {
        return Err(CliError::Other(format!("`{label}` failed with {status}")));
    }
    Ok(())
}

fn android_smoke(
    adb: &Path,
    serial: Option<&str>,
    app_id: &str,
    duration: Duration,
) -> Result<(), CliError> {
    eprintln!(
        "smoke: waiting {}s for Android app survival...",
        duration.as_secs()
    );
    std::thread::sleep(duration);

    let alive = adb_pidof(adb, serial, app_id)?;
    let logs =
        adb_logcat_dump(adb, serial).unwrap_or_else(|err| format!("logcat unavailable: {err}"));
    eprintln!("android logcat tail:\n{logs}");
    let _ = adb_force_stop(adb, serial, app_id);

    if alive {
        eprintln!(
            "smoke: Android app stayed alive for {}s",
            duration.as_secs()
        );
        Ok(())
    } else {
        Err(CliError::Other(format!(
            "Android app {app_id} was not running after {}s",
            duration.as_secs()
        )))
    }
}

fn adb_logcat_clear(adb: &Path, serial: Option<&str>) -> Result<(), CliError> {
    let mut cmd = Command::new(adb);
    if let Some(serial) = serial {
        cmd.arg("-s").arg(serial);
    }
    cmd.arg("logcat").arg("-c");
    run_adb_step(cmd, "adb logcat -c")
}

fn adb_logcat_dump(adb: &Path, serial: Option<&str>) -> Result<String, CliError> {
    let mut cmd = Command::new(adb);
    if let Some(serial) = serial {
        cmd.arg("-s").arg(serial);
    }
    let output = cmd
        .arg("logcat")
        .arg("-d")
        .arg("-t")
        .arg("200")
        .output()
        .map_err(|err| CliError::Other(format!("failed to run `adb logcat -d`: {err}")))?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "`adb logcat -d` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn adb_pidof(adb: &Path, serial: Option<&str>, app_id: &str) -> Result<bool, CliError> {
    let mut cmd = Command::new(adb);
    if let Some(serial) = serial {
        cmd.arg("-s").arg(serial);
    }
    let output = cmd
        .arg("shell")
        .arg("pidof")
        .arg(app_id)
        .output()
        .map_err(|err| CliError::Other(format!("failed to run `adb shell pidof`: {err}")))?;
    Ok(output.status.success() && !String::from_utf8_lossy(&output.stdout).trim().is_empty())
}

fn adb_force_stop(adb: &Path, serial: Option<&str>, app_id: &str) -> Result<(), CliError> {
    let mut cmd = Command::new(adb);
    if let Some(serial) = serial {
        cmd.arg("-s").arg(serial);
    }
    cmd.arg("shell").arg("am").arg("force-stop").arg(app_id);
    run_adb_step(cmd, "adb shell am force-stop")
}

fn run_ios_simulator(
    project_dir: &Path,
    profile: BuildProfile,
    smoke: Option<Duration>,
) -> Result<(), CliError> {
    if !cfg!(target_os = "macos") {
        return Err(CliError::Other(format!(
            "iOS Simulator run requires macOS, not {}",
            std::env::consts::OS
        )));
    }

    cmd_build(
        project_dir,
        profile,
        TargetPlatform::IosSimulator,
        BuildRole::Client,
    )
    .map_err(CliError::from)?;

    let manifest = ProjectManifest::load(project_dir)?;
    let app_name = manifest.project.name.clone();
    let bundle_id = format!("com.acacia.{}", sanitize_identifier(&app_name));
    let ios_project = project_dir
        .join("build")
        .join(TargetPlatform::IosSimulator.as_str())
        .join(profile.cargo_profile())
        .join("bundle")
        .join(format!("{app_name}-ios"));
    if !ios_project
        .join(format!("{app_name}.xcodeproj/project.pbxproj"))
        .exists()
    {
        return Err(CliError::Other(format!(
            "expected an iOS Simulator Xcode project at {} but found none",
            ios_project.display()
        )));
    }

    let app = build_ios_simulator_app(&ios_project, &app_name)?;
    let xcrun = resolve_xcrun()?;
    let simulator = select_ios_simulator(&xcrun)?;
    boot_ios_simulator(&xcrun, &simulator)?;
    simctl_install(&xcrun, &simulator.udid, &app)?;
    simctl_launch(&xcrun, &simulator.udid, &bundle_id)?;
    eprintln!(
        "launched {bundle_id} on {} ({})",
        simulator.name, simulator.udid
    );

    if let Some(duration) = smoke {
        ios_simulator_smoke(&xcrun, &simulator.udid, &bundle_id, &app_name, duration)?;
    }

    Ok(())
}

fn build_ios_simulator_app(ios_project: &Path, app_name: &str) -> Result<PathBuf, CliError> {
    let ios_project = ios_project.canonicalize().map_err(|err| {
        CliError::Other(format!(
            "failed to resolve iOS Simulator project path {}: {err}",
            ios_project.display()
        ))
    })?;
    let xcodebuild = resolve_xcodebuild()?;
    let build_dir = ios_project.join("build/Debug-iphonesimulator");
    std::fs::create_dir_all(&build_dir).map_err(|err| {
        CliError::Other(format!(
            "failed to create iOS Simulator build dir {}: {err}",
            build_dir.display()
        ))
    })?;
    let xcodeproj = ios_project.join(format!("{app_name}.xcodeproj"));
    eprintln!(
        "building iOS Simulator app with {}...",
        xcodebuild.display()
    );
    let status = Command::new(&xcodebuild)
        .arg("-project")
        .arg(&xcodeproj)
        .arg("-target")
        .arg(app_name)
        .arg("-configuration")
        .arg("Debug")
        .arg("-sdk")
        .arg("iphonesimulator")
        .arg("CODE_SIGNING_ALLOWED=NO")
        .arg("ARCHS=arm64")
        .arg("ONLY_ACTIVE_ARCH=YES")
        .arg(format!("CONFIGURATION_BUILD_DIR={}", build_dir.display()))
        .arg("build")
        .status()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to launch xcodebuild at {}: {err}",
                xcodebuild.display()
            ))
        })?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "xcodebuild iOS Simulator build failed with status {status}"
        )));
    }

    let app = build_dir.join(format!("{app_name}.app"));
    if app.join("Info.plist").exists() {
        Ok(app)
    } else {
        Err(CliError::Other(format!(
            "xcodebuild reported success but no app bundle was found at {}",
            app.display()
        )))
    }
}

fn resolve_xcodebuild() -> Result<PathBuf, CliError> {
    which("xcodebuild").map(PathBuf::from).ok_or_else(|| {
        CliError::Other("could not find `xcodebuild` on PATH; install Xcode".to_string())
    })
}

fn resolve_xcrun() -> Result<PathBuf, CliError> {
    which("xcrun")
        .map(PathBuf::from)
        .ok_or_else(|| CliError::Other("could not find `xcrun` on PATH; install Xcode".to_string()))
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SimctlDevice {
    name: String,
    udid: String,
    state: String,
}

fn select_ios_simulator(xcrun: &Path) -> Result<SimctlDevice, CliError> {
    if let Some(udid) = std::env::var("ACACIA_IOS_SIMULATOR_UDID")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return Ok(SimctlDevice {
            name: "ACACIA_IOS_SIMULATOR_UDID".to_string(),
            udid,
            state: "Unknown".to_string(),
        });
    }

    let booted = simctl_list_devices(xcrun, &["devices", "booted"])?;
    if let Some(device) = parse_simctl_devices(&booted).into_iter().next() {
        return Ok(device);
    }

    let available = simctl_list_devices(xcrun, &["devices", "available"])?;
    let devices = parse_simctl_devices(&available);
    devices
        .iter()
        .find(|device| device.name.contains("iPhone"))
        .cloned()
        .or_else(|| devices.into_iter().next())
        .ok_or_else(|| {
            CliError::Other(
                "no available iOS Simulator devices found; install a Simulator runtime in Xcode"
                    .to_string(),
            )
        })
}

fn simctl_list_devices(xcrun: &Path, args: &[&str]) -> Result<String, CliError> {
    let output = Command::new(xcrun)
        .arg("simctl")
        .arg("list")
        .args(args)
        .output()
        .map_err(|err| CliError::Other(format!("failed to run `xcrun simctl list`: {err}")))?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "`xcrun simctl list {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn parse_simctl_devices(output: &str) -> Vec<SimctlDevice> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let state_start = line.rfind(" (")?;
            let state = line
                .get(state_start + 2..line.len().checked_sub(1)?)?
                .to_string();
            let prefix = line.get(..state_start)?;
            let udid_start = prefix.rfind(" (")?;
            let name = prefix.get(..udid_start)?.trim().to_string();
            let udid = prefix
                .get(udid_start + 2..prefix.len().checked_sub(1)?)?
                .to_string();
            (!name.is_empty() && !udid.is_empty()).then_some(SimctlDevice { name, udid, state })
        })
        .collect()
}

fn boot_ios_simulator(xcrun: &Path, simulator: &SimctlDevice) -> Result<(), CliError> {
    if simulator.state != "Booted" {
        let output = Command::new(xcrun)
            .arg("simctl")
            .arg("boot")
            .arg(&simulator.udid)
            .output()
            .map_err(|err| CliError::Other(format!("failed to run `xcrun simctl boot`: {err}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.contains("Unable to boot device in current state: Booted") {
                return Err(CliError::Other(format!(
                    "`xcrun simctl boot {}` failed: {}",
                    simulator.udid,
                    stderr.trim()
                )));
            }
        }
    }

    let status = Command::new(xcrun)
        .arg("simctl")
        .arg("bootstatus")
        .arg(&simulator.udid)
        .arg("-b")
        .status()
        .map_err(|err| {
            CliError::Other(format!("failed to run `xcrun simctl bootstatus`: {err}"))
        })?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "`xcrun simctl bootstatus {}` failed with {status}",
            simulator.udid
        )));
    }
    Ok(())
}

fn simctl_install(xcrun: &Path, udid: &str, app: &Path) -> Result<(), CliError> {
    eprintln!("installing {} into simulator {udid}...", app.display());
    let status = Command::new(xcrun)
        .arg("simctl")
        .arg("install")
        .arg(udid)
        .arg(app)
        .status()
        .map_err(|err| CliError::Other(format!("failed to run `xcrun simctl install`: {err}")))?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "`xcrun simctl install {udid} {}` failed with {status}",
            app.display()
        )));
    }
    Ok(())
}

fn simctl_launch(xcrun: &Path, udid: &str, bundle_id: &str) -> Result<(), CliError> {
    let output = Command::new(xcrun)
        .arg("simctl")
        .arg("launch")
        .arg(udid)
        .arg(bundle_id)
        .output()
        .map_err(|err| CliError::Other(format!("failed to run `xcrun simctl launch`: {err}")))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "`xcrun simctl launch {udid} {bundle_id}` failed: {}",
            detail.trim()
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.trim().is_empty() {
        eprintln!("{}", stdout.trim());
    }
    Ok(())
}

fn ios_simulator_smoke(
    xcrun: &Path,
    udid: &str,
    bundle_id: &str,
    app_name: &str,
    duration: Duration,
) -> Result<(), CliError> {
    eprintln!(
        "smoke: waiting {}s for iOS Simulator app survival...",
        duration.as_secs()
    );
    std::thread::sleep(duration);

    let terminate = Command::new(xcrun)
        .arg("simctl")
        .arg("terminate")
        .arg(udid)
        .arg(bundle_id)
        .output()
        .map_err(|err| CliError::Other(format!("failed to run `xcrun simctl terminate`: {err}")))?;
    let logs = simctl_log_show(xcrun, udid, app_name)
        .unwrap_or_else(|err| format!("simctl logs unavailable: {err}"));
    eprintln!("iOS Simulator log tail:\n{logs}");

    if terminate.status.success() {
        eprintln!(
            "smoke: iOS Simulator app stayed alive for {}s",
            duration.as_secs()
        );
        Ok(())
    } else {
        Err(CliError::Other(format!(
            "iOS Simulator app {bundle_id} was not running after {}s: {}",
            duration.as_secs(),
            String::from_utf8_lossy(&terminate.stderr).trim()
        )))
    }
}

fn simctl_log_show(xcrun: &Path, udid: &str, app_name: &str) -> Result<String, CliError> {
    let output = Command::new(xcrun)
        .arg("simctl")
        .arg("spawn")
        .arg(udid)
        .arg("log")
        .arg("show")
        .arg("--last")
        .arg("1m")
        .arg("--style")
        .arg("compact")
        .arg("--predicate")
        .arg(format!("process == \"{app_name}\""))
        .output()
        .map_err(|err| CliError::Other(format!("failed to run simulator log show: {err}")))?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "simulator log show failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Minimal `which`: is `name` resolvable on `PATH`?
fn which(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        candidate.is_file().then_some(candidate)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_duration_rejects_zero_seconds() {
        assert_eq!(smoke_duration(None).unwrap(), None);
        assert_eq!(
            smoke_duration(Some(3)).unwrap(),
            Some(Duration::from_secs(3))
        );
        assert!(smoke_duration(Some(0)).is_err());
    }

    #[test]
    fn server_run_accepts_only_host_compatible_desktop_targets() {
        let host = TargetPlatform::detect_host();
        assert_eq!(server_target_runs_on_host(host), host.is_native_host());
        assert!(!server_target_runs_on_host(TargetPlatform::Android));
        assert!(!server_target_runs_on_host(TargetPlatform::Ios));
        assert!(!server_target_runs_on_host(TargetPlatform::Web));
    }

    #[test]
    fn simctl_device_parser_reads_booted_and_shutdown_devices() {
        let devices = parse_simctl_devices(
            r#"
== Devices ==
-- iOS 19.0 --
    iPhone 16 Pro (11111111-2222-3333-4444-555555555555) (Booted)
    iPad Air 13-inch (66666666-7777-8888-9999-AAAAAAAAAAAA) (Shutdown)
"#,
        );

        assert_eq!(
            devices,
            vec![
                SimctlDevice {
                    name: "iPhone 16 Pro".to_string(),
                    udid: "11111111-2222-3333-4444-555555555555".to_string(),
                    state: "Booted".to_string(),
                },
                SimctlDevice {
                    name: "iPad Air 13-inch".to_string(),
                    udid: "66666666-7777-8888-9999-AAAAAAAAAAAA".to_string(),
                    state: "Shutdown".to_string(),
                },
            ]
        );
    }
}
