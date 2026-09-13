use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use acacia_build::bundle::{resolve_android_sdk, sanitize_identifier};
use acacia_build::cmd_build;
use acacia_build::{BuildProfile, ImportRole, TargetPlatform};
use acacia_project::manifest::ProjectManifest;

use crate::error::RunError as CliError;

pub(super) fn run_android(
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
        ImportRole::Client,
    )
    .map_err(CliError::from)?;

    let manifest = ProjectManifest::load(project_dir)?;
    let app_name = manifest.project.name.clone();
    let app_id = format!("com.acacia.{}", sanitize_identifier(&app_name));

    // 2. Locate the emitted Gradle project. Mirrors `BuildContext::new` +
    //    `bundle_android`: build/<target>/<profile>/bundle/<name>-android.
    let gradle_project = project_dir
        .join("builds")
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
    if acacia_fs::find_executable("gradle").is_some() {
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
    if acacia_fs::find_executable("adb").is_some() {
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
