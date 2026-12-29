use std::path::{Path, PathBuf};

use acacia_fs::{WalkOptions, copy_dir_if_exists, walk_files};
use acacia_project::bundle_staging::{StagedDestinations, reserve_destination, stage_native_libraries};
use acacia_project::manifest::BundleSection;
use acacia_project::platform::ANDROID_MIN_OS_VERSION;

use super::apple::xml_escaped;
use super::{find_named_or_ext, identifier_suffix};

mod project;

/// The project test harness reports results over the network.
const TEST_TRANSPORT_PERMISSION: &str = "android.permission.INTERNET";

pub fn bundle_android(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
    source_project: &Path,
    bundle: &BundleSection,
    project_tests: bool,
) -> Result<(), std::io::Error> {
    let activity = project::activity_name(&bundle.android)?;
    let sources = project::source_files(source_project, &bundle.android)?;
    let project_dir = output_dir.join(format!("{app_name}-android"));
    let app_dir = project_dir.join("app");
    let main_dir = app_dir.join("src/main");
    let jni_dir = main_dir.join("jniLibs/arm64-v8a");
    let assets_dir = main_dir.join("assets");
    let native_lib = find_named_or_ext(linked_dir, "libacacia_runtime.so", "so")
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "missing Android runtime .so"))?;

    let tools: toml::Table =
        toml::from_str(include_str!("../../../../.config/dev-tools.toml")).map_err(std::io::Error::other)?;
    let build_tools = tools
        .get("android-build-tools")
        .and_then(toml::Value::as_str)
        .filter(|version| !version.is_empty())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "android-build-tools must be a nonempty string in .config/dev-tools.toml",
            )
        })?;

    project::stage_sources(&main_dir.join("project-java"), &sources)?;
    let java_dir = main_dir.join("java/com/acacia/audio");
    std::fs::create_dir_all(&java_dir)?;
    std::fs::write(
        java_dir.join("AudioFocus.java"),
        include_str!("../../../acacia-audio/platform/android/com/acacia/audio/AudioFocus.java"),
    )?;
    std::fs::write(
        java_dir.join("AudioDevices.java"),
        include_str!("../../../acacia-audio/platform/android/com/acacia/audio/AudioDevices.java"),
    )?;
    std::fs::write(
        java_dir.join("MidiConnection.java"),
        include_str!("../../../acacia-audio/platform/android/com/acacia/audio/MidiConnection.java"),
    )?;
    std::fs::write(
        java_dir.join("MidiDeviceOwner.java"),
        include_str!("../../../acacia-audio/platform/android/com/acacia/audio/MidiDeviceOwner.java"),
    )?;

    // Re-stage the inputs we own from scratch so a rebuild never ships a stale
    // managed library or asset left behind by an earlier bundle (e.g. a `.so`
    // that has since moved from `assets/` to `jniLibs/`). Gradle's own build
    // outputs live elsewhere in the project and are left untouched.
    let _ = std::fs::remove_dir_all(&jni_dir);
    let _ = std::fs::remove_dir_all(&assets_dir);
    std::fs::create_dir_all(&jni_dir)?;
    std::fs::create_dir_all(&assets_dir)?;

    let runtime_destination = jni_dir.join("libacacia_runtime.so");
    std::fs::copy(native_lib, &runtime_destination)?;
    copy_dir_if_exists(&linked_dir.join("data"), &assets_dir.join("data"))?;
    stage_android_scripts(&linked_dir.join("scripts"), &jni_dir, &assets_dir.join("scripts"))?;
    let mut jni_destinations = StagedDestinations::new("android");
    reserve_destination(&mut jni_destinations, &runtime_destination, "Acacia Android runtime")?;
    let managed_destination = jni_dir.join(ANDROID_MANAGED_SONAME);
    if managed_destination.exists() {
        reserve_destination(&mut jni_destinations, &managed_destination, "managed NativeAOT library")?;
    }
    stage_native_libraries(source_project, bundle, "android", &jni_dir, &mut jni_destinations)?;

    std::fs::write(
        project_dir.join("settings.gradle"),
        format!(
            r#"pluginManagement {{
    repositories {{
        google()
        mavenCentral()
        gradlePluginPortal()
    }}
}}
dependencyResolutionManagement {{
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {{
        google()
        mavenCentral()
    }}
}}
rootProject.name = "{app_name}"
include ":app"
"#
        ),
    )?;
    std::fs::write(
        project_dir.join("build.gradle"),
        r#"plugins {
    id "com.android.application" version "9.5.1" apply false
}
"#,
    )?;
    std::fs::write(
        app_dir.join("build.gradle"),
        format!(
            r#"plugins {{
    id "com.android.application"
}}

android {{
    namespace = "com.acacia.{id}"
    compileSdk = 37
    compileSdkMinor = 2
    buildToolsVersion = "{build_tools}"
    enableKotlin = false
    sourceSets.main.java.srcDirs += "src/main/project-java"

    defaultConfig {{
        applicationId = "com.acacia.{id}"
        minSdk = {ANDROID_MIN_OS_VERSION}
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }}

    buildTypes {{
        release {{
            if (project.hasProperty("acaciaDebugSignRelease")) {{
                signingConfig = signingConfigs.getByName("debug")
            }}
        }}
    }}
}}
"#,
            id = identifier_suffix(app_name, project_tests),
        ),
    )?;
    let mut permissions: Vec<&str> = bundle.android.permissions.iter().map(String::as_str).collect();
    if project_tests && !permissions.contains(&TEST_TRANSPORT_PERMISSION) {
        permissions.push(TEST_TRANSPORT_PERMISSION);
    }
    let uses_permissions: String = permissions
        .iter()
        .map(|name| format!("    <uses-permission android:name=\"{}\" />\n", xml_escaped(name)))
        .collect();
    std::fs::write(
        main_dir.join("AndroidManifest.xml"),
        format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
{uses_permissions}    <application
        android:allowBackup="false"
        android:hasCode="true"
        android:label="{app_name}">
        <activity
            android:name="{activity}"
            android:configChanges="keyboard|keyboardHidden|orientation|screenSize"
            android:exported="true"
            android:screenOrientation="fullSensor">
            <meta-data android:name="android.app.lib_name" android:value="acacia_runtime" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
"#,
            app_name = app_name,
        ),
    )?;

    write_gradle_wrapper(&project_dir)?;

    // Emit a manifest of every bundled asset (paths relative to `assets/`).
    // On Android the runtime cannot recursively enumerate APK asset
    // directories through AAssetManager, so it reads this list to know which
    // files to extract to internal storage on launch.
    write_android_asset_manifest(&assets_dir)?;

    // `local.properties` points Gradle at the host SDK so the emitted project
    // builds both from our CLI and when opened directly in Android Studio.
    // Best effort: skipped when no SDK can be located.
    if let Some(sdk) = resolve_android_sdk() {
        std::fs::write(
            project_dir.join("local.properties"),
            format!("sdk.dir={}\n", sdk.display()),
        )?;
    }

    Ok(())
}

/// The Gradle wrapper script, relative to the generated project, that builds
/// it. The project carries the wrapper so a host needs only a JDK: the
/// wrapper fetches the Gradle distribution its properties pin, and checks it
/// against their checksum.
pub const GRADLE_WRAPPER: &str = if cfg!(windows) { "gradlew.bat" } else { "gradlew" };

/// The Gradle 9.8.2 wrapper, as Gradle's own `wrapper` task writes it, by
/// path relative to the generated project.
const GRADLE_WRAPPER_FILES: [(&str, &[u8]); 4] = [
    ("gradlew", include_bytes!("android/gradle-wrapper/gradlew")),
    ("gradlew.bat", include_bytes!("android/gradle-wrapper/gradlew.bat")),
    (
        "gradle/wrapper/gradle-wrapper.jar",
        include_bytes!("android/gradle-wrapper/gradle-wrapper.jar"),
    ),
    (
        "gradle/wrapper/gradle-wrapper.properties",
        include_bytes!("android/gradle-wrapper/gradle-wrapper.properties"),
    ),
];

fn write_gradle_wrapper(project_dir: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(project_dir.join("gradle/wrapper"))?;
    for (path, bytes) in GRADLE_WRAPPER_FILES {
        std::fs::write(project_dir.join(path), bytes)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(project_dir.join("gradlew"), std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Name of the asset-extraction manifest emitted into `assets/`. Must match the
/// constant the Android runtime reads (`acacia-winit` asset extraction).
const ANDROID_ASSET_MANIFEST: &str = "acacia_asset_manifest.txt";

/// Fixed soname under which the managed NativeAOT scripting library is staged
/// into `jniLibs/`. Android API 29+ refuses to `dlopen` executable code from
/// app-writable storage, so the managed library cannot ride along in the
/// extracted `assets/scripts/` tree like other platforms; it must live in the
/// read-only `nativeLibraryDir`. The runtime loads it by this exact name (see
/// the matching constant in `acacia-runtime`), letting the dynamic linker
/// resolve it from `nativeLibraryDir`.
const ANDROID_MANAGED_SONAME: &str = "libacacia_managed_scripts.so";

/// Stage a project's managed-scripting payload into the Android Gradle project.
///
/// The NativeAOT shared library goes into `jniLibs/` (read-only
/// `nativeLibraryDir`) under [`ANDROID_MANAGED_SONAME`]; the runtime loads it
/// from there by name. Data files the managed runtime reads at startup --
/// notably `field_map.bin` -- go into `assets/scripts/` for extraction to
/// internal storage. NativeAOT debug artifacts (`*.so.dbg`, `*.pdb`) and the
/// engine's XML doc are dropped: none are needed at runtime, and a stripped
/// Android build would otherwise carry tens of megabytes of dead weight.
///
/// Only the first shared library (sorted, matching the runtime's selection) is
/// staged as the managed library; a project is expected to produce a single
/// game assembly.
fn stage_android_scripts(scripts_src: &Path, jni_dir: &Path, assets_scripts_dir: &Path) -> Result<(), std::io::Error> {
    if !scripts_src.is_dir() {
        return Ok(());
    }

    let mut entries: Vec<PathBuf> = std::fs::read_dir(scripts_src)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    entries.sort();

    let mut managed_lib_staged = false;
    for path in entries {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");

        if extension == "so" {
            if !managed_lib_staged {
                std::fs::create_dir_all(jni_dir)?;
                std::fs::copy(&path, jni_dir.join(ANDROID_MANAGED_SONAME))?;
                managed_lib_staged = true;
            }
            continue;
        }

        if matches!(extension, "dbg" | "pdb" | "xml") {
            continue;
        }

        std::fs::create_dir_all(assets_scripts_dir)?;
        std::fs::copy(&path, assets_scripts_dir.join(name))?;
    }

    Ok(())
}

fn write_android_asset_manifest(assets_dir: &Path) -> Result<(), std::io::Error> {
    let mut lines: Vec<String> = walk_files(assets_dir, WalkOptions::default().missing_dir_empty())?
        .iter()
        .filter_map(|path| path.strip_prefix(assets_dir).ok())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| rel != ANDROID_ASSET_MANIFEST)
        .collect();
    lines.sort();
    std::fs::write(assets_dir.join(ANDROID_ASSET_MANIFEST), lines.join("\n"))
}

/// Locate the Android SDK root: `ANDROID_HOME`, then `ANDROID_SDK_ROOT`, then
/// the directory Android Studio installs to on this host, then the SDK whose
/// `platform-tools` holds the `adb` on PATH.
pub fn resolve_android_sdk() -> Option<PathBuf> {
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if path.exists() {
                return Some(path);
            }
        }
    }
    conventional_android_sdk()
        .filter(|path| path.exists())
        .or_else(|| acacia_fs::find_executable("adb").and_then(|adb| adb_android_sdk(&adb)))
}

fn conventional_android_sdk() -> Option<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("LOCALAPPDATA")?;
        return Some(PathBuf::from(root).join("Android/Sdk"));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        Some(home.join("Library/Android/sdk"))
    } else {
        Some(home.join("Android/Sdk"))
    }
}

/// The SDK that installed `adb` as its `platform-tools/adb`, following links.
/// An `adb` packaged on its own, such as a distribution or Homebrew package,
/// has no SDK `licenses` beside its `platform-tools` and names no SDK.
pub(super) fn adb_android_sdk(adb: &Path) -> Option<PathBuf> {
    let adb = adb.canonicalize().ok()?;
    let platform_tools = adb.parent().filter(|dir| dir.ends_with("platform-tools"))?;
    let sdk = platform_tools.parent()?;
    sdk.join("licenses").is_dir().then(|| sdk.to_path_buf())
}
