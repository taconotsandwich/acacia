use std::path::{Path, PathBuf};

use crate::platform::TargetPlatform;

/// Bundle a game build into a macOS .app bundle.
pub fn bundle_macos(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let app_dir = output_dir.join(format!("{}.app", app_name));
    if app_dir.exists() {
        std::fs::remove_dir_all(&app_dir)?;
    }
    let contents = app_dir.join("Contents");
    let macos_dir = contents.join("MacOS");
    let resources = contents.join("Resources");

    std::fs::create_dir_all(&macos_dir)?;
    std::fs::create_dir_all(&resources)?;

    std::fs::copy(executable, macos_dir.join(app_name))?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("data"),
        &resources.join("data"),
    )?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("scripts"),
        &resources.join("scripts"),
    )?;

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{id}</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
</dict>
</plist>"#,
        name = app_name,
        id = app_name.to_lowercase(),
    );
    std::fs::write(contents.join("Info.plist"), plist)?;

    Ok(())
}

/// Bundle a game build for Windows.
pub fn bundle_windows(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let bundle_dir = output_dir.join(app_name);
    std::fs::create_dir_all(&bundle_dir)?;
    std::fs::copy(executable, bundle_dir.join(format!("{}.exe", app_name)))?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("data"),
        &bundle_dir.join("data"),
    )?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("scripts"),
        &bundle_dir.join("scripts"),
    )?;
    Ok(())
}

/// Bundle a game build for Linux.
pub fn bundle_linux(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let bundle_dir = output_dir.join(app_name);
    std::fs::create_dir_all(&bundle_dir)?;
    std::fs::copy(executable, bundle_dir.join(app_name))?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("data"),
        &bundle_dir.join("data"),
    )?;
    copy_optional_dir(
        &executable_parent_payload(executable).join("scripts"),
        &bundle_dir.join("scripts"),
    )?;

    let script = format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n./{}\n", app_name);
    let script_path = bundle_dir.join("launch.sh");
    std::fs::write(&script_path, script)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))?;
        let exe_path = bundle_dir.join(app_name);
        std::fs::set_permissions(&exe_path, std::fs::Permissions::from_mode(0o755))?;
    }

    Ok(())
}

pub fn bundle_android(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
) -> Result<(), std::io::Error> {
    let project_dir = output_dir.join(format!("{app_name}-android"));
    let app_dir = project_dir.join("app");
    let main_dir = app_dir.join("src/main");
    let jni_dir = main_dir.join("jniLibs/arm64-v8a");
    let assets_dir = main_dir.join("assets");

    // Re-stage the inputs we own from scratch so a rebuild never ships a stale
    // managed library or asset left behind by an earlier bundle (e.g. a `.so`
    // that has since moved from `assets/` to `jniLibs/`). Gradle's own build
    // outputs live elsewhere in the project and are left untouched.
    let _ = std::fs::remove_dir_all(&jni_dir);
    let _ = std::fs::remove_dir_all(&assets_dir);
    std::fs::create_dir_all(&jni_dir)?;
    std::fs::create_dir_all(&assets_dir)?;

    let native_lib =
        find_named_or_ext(linked_dir, "libacacia_runtime.so", "so").ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing Android runtime .so")
        })?;
    std::fs::copy(native_lib, jni_dir.join("libacacia_runtime.so"))?;
    copy_optional_dir(&linked_dir.join("data"), &assets_dir.join("data"))?;
    stage_android_scripts(
        &linked_dir.join("scripts"),
        &jni_dir,
        &assets_dir.join("scripts"),
    )?;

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
    id "com.android.application" version "8.6.1" apply false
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
    namespace "com.acacia.{id}"
    compileSdk 35

    defaultConfig {{
        applicationId "com.acacia.{id}"
        minSdk 26
        targetSdk 35
        versionCode 1
        versionName "1.0"
    }}
}}
"#,
            id = sanitize_identifier(app_name),
        ),
    )?;
    std::fs::write(
        main_dir.join("AndroidManifest.xml"),
        format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application
        android:allowBackup="false"
        android:hasCode="false"
        android:label="{app_name}">
        <activity
            android:name="android.app.NativeActivity"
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
fn stage_android_scripts(
    scripts_src: &Path,
    jni_dir: &Path,
    assets_scripts_dir: &Path,
) -> Result<(), std::io::Error> {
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
    let mut lines: Vec<String> = collect_files(assets_dir)?
        .iter()
        .filter_map(|path| path.strip_prefix(assets_dir).ok())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| rel != ANDROID_ASSET_MANIFEST)
        .collect();
    lines.sort();
    std::fs::write(assets_dir.join(ANDROID_ASSET_MANIFEST), lines.join("\n"))
}

/// Locate the Android SDK root from the standard environment variables, falling
/// back to the conventional macOS install path.
pub(crate) fn resolve_android_sdk() -> Option<PathBuf> {
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if path.exists() {
                return Some(path);
            }
        }
    }
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home).join("Library/Android/sdk");
    path.exists().then_some(path)
}

pub fn bundle_ios(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
    target: TargetPlatform,
) -> Result<(), std::io::Error> {
    // Device and simulator share every file; they differ only in which SDK
    // Xcode links against. `aarch64-apple-ios-sim` -> iphonesimulator,
    // `aarch64-apple-ios` -> iphoneos.
    let sdkroot = if target == TargetPlatform::IosSimulator {
        "iphonesimulator"
    } else {
        "iphoneos"
    };
    let project_dir = output_dir.join(format!("{app_name}-ios"));
    let app_dir = project_dir.join("App");
    let libraries_dir = project_dir.join("Libraries");
    let sources_dir = project_dir.join("Sources");
    let xcodeproj_dir = project_dir.join(format!("{app_name}.xcodeproj"));

    std::fs::create_dir_all(&app_dir)?;
    std::fs::create_dir_all(&libraries_dir)?;
    std::fs::create_dir_all(&sources_dir)?;
    std::fs::create_dir_all(&xcodeproj_dir)?;

    let runtime = find_named_or_ext(linked_dir, "libacacia_runtime.a", "a").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "missing iOS runtime static library",
        )
    })?;
    std::fs::copy(runtime, libraries_dir.join("libacacia_runtime.a"))?;
    // iOS app bundles are flat: resources must land at the `.app` root, not in a
    // `Resources/` subdirectory (that is the macOS layout, which MobileInstallation
    // rejects with "bundle format unrecognized"). Stage `data`/`scripts` directly
    // under the project dir so the pbxproj folder references copy them to
    // `<App>.app/data` and `<App>.app/scripts`, where the runtime's data-dir
    // discovery probes first (the executable's sibling `data`).
    copy_optional_dir(&linked_dir.join("data"), &project_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &project_dir.join("scripts"))?;

    // When the C# scripts were built as a NativeAOT static archive, stage the
    // managed game assembly and the runtime-pack libraries it needs into
    // Libraries/ and statically link them via OTHER_LDFLAGS. CoreCLR (dev)
    // builds carry no archive, so this is a no-op and the app links only the
    // Rust runtime.
    let mut ldflags = vec![
        "-lacacia_runtime".to_string(),
        "-lobjc".to_string(),
        "-liconv".to_string(),
    ];
    if let Some(managed) = stage_ios_managed_link(linked_dir, &libraries_dir)? {
        ldflags.extend(managed);
        // The managed archive and link manifest are build inputs, not runtime
        // resources — drop them from the staged `scripts/` payload.
        let bundle_scripts = project_dir.join("scripts");
        let _ = std::fs::remove_file(bundle_scripts.join("aot-ios-link.manifest"));
        if bundle_scripts.exists() {
            for entry in std::fs::read_dir(&bundle_scripts)? {
                let path = entry?.path();
                if path.extension().and_then(|e| e.to_str()) == Some("a") {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    std::fs::write(
        sources_dir.join("main.m"),
        r#"#import <UIKit/UIKit.h>

extern void acacia_runtime_run_native(void);

int main(int argc, char * argv[]) {
    @autoreleasepool {
        acacia_runtime_run_native();
        return 0;
    }
}
"#,
    )?;
    std::fs::write(
        app_dir.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{app_name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{id}</string>
    <key>CFBundleName</key>
    <string>{app_name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
    <key>MinimumOSVersion</key>
    <string>13.0</string>
    <key>UILaunchScreen</key>
    <dict/>
    <key>UISupportedInterfaceOrientations</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>
</dict>
</plist>
"#,
            app_name = app_name,
            id = sanitize_identifier(app_name),
        ),
    )?;
    std::fs::write(
        xcodeproj_dir.join("project.pbxproj"),
        ios_pbxproj(app_name, &sanitize_identifier(app_name), sdkroot, &ldflags),
    )?;
    let readme = if target == TargetPlatform::IosSimulator {
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. It targets the iOS Simulator (SDKROOT=iphonesimulator); build with `xcodebuild -project <name>.xcodeproj -sdk iphonesimulator` and run via `xcrun simctl install/launch` (no code signing required).\n"
    } else {
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. It targets iOS devices (SDKROOT=iphoneos); use Xcode signing to produce an installable IPA.\n"
    };
    std::fs::write(project_dir.join("README.txt"), readme)?;

    Ok(())
}

/// Stage the managed NativeAOT archive plus the runtime-pack libraries it links
/// against (recorded in `aot-ios-link.manifest`) into `libraries_dir`, and
/// return the `OTHER_LDFLAGS` entries that statically link the managed runtime
/// into the app. Returns `None` when no static archive was produced (CoreCLR
/// builds), leaving the app with the Rust runtime only.
fn stage_ios_managed_link(
    linked_dir: &Path,
    libraries_dir: &Path,
) -> Result<Option<Vec<String>>, std::io::Error> {
    let scripts_dir = linked_dir.join("scripts");
    let manifest_path = scripts_dir.join("aot-ios-link.manifest");
    if !manifest_path.exists() {
        return Ok(None);
    }

    // The managed game assembly is the single static archive under scripts/.
    let Some(managed) = collect_files(&scripts_dir)?
        .into_iter()
        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("a"))
    else {
        return Ok(None);
    };
    let managed_name = managed
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "managed archive has no name",
            )
        })?
        .to_string();
    std::fs::copy(&managed, libraries_dir.join(&managed_name))?;

    // `-force_load` keeps the whole managed archive so NativeAOT runtime
    // initialization and reflection metadata are not dead-stripped.
    let mut flags = vec![
        "-force_load".to_string(),
        format!("$(PROJECT_DIR)/Libraries/{managed_name}"),
    ];

    let manifest = std::fs::read_to_string(&manifest_path)?;
    for line in manifest.lines() {
        let line = line.trim();
        if let Some(lib) = line.strip_prefix("LIB:") {
            let lib_path = Path::new(lib);
            let Some(name) = lib_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if lib_path.exists() {
                std::fs::copy(lib_path, libraries_dir.join(name))?;
                flags.push(format!("$(PROJECT_DIR)/Libraries/{name}"));
            }
        } else if let Some(framework) = line.strip_prefix("FRAMEWORK:") {
            flags.push("-framework".to_string());
            flags.push(framework.to_string());
        } else if let Some(syslib) = line.strip_prefix("SYSLIB:") {
            flags.push(format!("-l{syslib}"));
        }
    }
    // The runtime pack's Apple bindings (Network, CryptoKit) link against the
    // Swift runtime libraries.
    flags.push("-L/usr/lib/swift".to_string());

    Ok(Some(flags))
}

fn executable_parent_payload(executable: &Path) -> PathBuf {
    executable
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(PathBuf::new)
}

fn copy_optional_dir(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    if !src.exists() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    if !dir.exists() {
        return Ok(files);
    }
    collect_files_inner(dir, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

fn find_named_or_ext(dir: &Path, name: &str, ext: &str) -> Option<PathBuf> {
    let files = collect_files(dir).ok()?;
    files
        .iter()
        .find(|path| path.file_name().and_then(|value| value.to_str()) == Some(name))
        .cloned()
        .or_else(|| {
            files
                .into_iter()
                .find(|path| path.extension().and_then(|value| value.to_str()) == Some(ext))
        })
}

pub(crate) fn sanitize_identifier(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "game".to_string()
    } else {
        trimmed
    }
}

fn ios_pbxproj(
    app_name: &str,
    bundle_id_suffix: &str,
    sdkroot: &str,
    ldflags: &[String],
) -> String {
    // pbxproj array form, one quoted flag per line, so paths with `$(...)` and
    // dotted archive names survive without manual shell quoting.
    let other_ldflags = ldflags
        .iter()
        .map(|flag| format!("                    \"{flag}\","))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"// !$*UTF8*$!
{{
    archiveVersion = 1;
    classes = {{}};
    objectVersion = 56;
    objects = {{
        000000000000000000000001 /* Project object */ = {{
            isa = PBXProject;
            attributes = {{
                LastUpgradeCheck = 1500;
                TargetAttributes = {{
                    000000000000000000000002 = {{
                        CreatedOnToolsVersion = 15.0;
                    }};
                }};
            }};
            buildConfigurationList = 000000000000000000000020 /* Build configuration list for PBXProject */;
            compatibilityVersion = "Xcode 14.0";
            developmentRegion = en;
            hasScannedForEncodings = 0;
            knownRegions = (en, Base);
            mainGroup = 000000000000000000000003;
            productRefGroup = 000000000000000000000004;
            projectDirPath = "";
            projectRoot = "";
            targets = (000000000000000000000002);
        }};
        000000000000000000000002 /* {app_name} */ = {{
            isa = PBXNativeTarget;
            buildConfigurationList = 000000000000000000000030 /* Build configuration list for PBXNativeTarget */;
            buildPhases = (
                000000000000000000000010 /* Sources */,
                000000000000000000000011 /* Frameworks */,
                000000000000000000000012 /* Resources */,
            );
            buildRules = ();
            dependencies = ();
            name = "{app_name}";
            productName = "{app_name}";
            productReference = 000000000000000000000005 /* {app_name}.app */;
            productType = "com.apple.product-type.application";
        }};
        000000000000000000000003 = {{
            isa = PBXGroup;
            children = (
                000000000000000000000006 /* Sources */,
                000000000000000000000007 /* Resources */,
                000000000000000000000008 /* Libraries */,
                000000000000000000000009 /* App */,
                00000000000000000000000A /* Frameworks */,
                000000000000000000000004 /* Products */,
            );
            sourceTree = "<group>";
        }};
        00000000000000000000000A /* Frameworks */ = {{
            isa = PBXGroup;
            children = (
                000000000000000000000060 /* Metal.framework */,
                000000000000000000000061 /* QuartzCore.framework */,
                000000000000000000000062 /* UIKit.framework */,
                000000000000000000000063 /* Foundation.framework */,
                000000000000000000000064 /* CoreFoundation.framework */,
                000000000000000000000065 /* CoreGraphics.framework */,
                000000000000000000000066 /* Security.framework */,
                000000000000000000000067 /* AudioToolbox.framework */,
                000000000000000000000068 /* CoreAudio.framework */,
            );
            name = Frameworks;
            sourceTree = "<group>";
        }};
        000000000000000000000004 /* Products */ = {{
            isa = PBXGroup;
            children = (000000000000000000000005 /* {app_name}.app */);
            name = Products;
            sourceTree = "<group>";
        }};
        000000000000000000000006 /* Sources */ = {{
            isa = PBXGroup;
            children = (000000000000000000000040 /* main.m */);
            path = Sources;
            sourceTree = "<group>";
        }};
        000000000000000000000007 /* Resources */ = {{
            isa = PBXGroup;
            children = (
                000000000000000000000041 /* data */,
                000000000000000000000044 /* scripts */,
            );
            name = Resources;
            sourceTree = "<group>";
        }};
        000000000000000000000008 /* Libraries */ = {{
            isa = PBXGroup;
            children = (000000000000000000000042 /* libacacia_runtime.a */);
            path = Libraries;
            sourceTree = "<group>";
        }};
        000000000000000000000009 /* App */ = {{
            isa = PBXGroup;
            children = (000000000000000000000043 /* Info.plist */);
            path = App;
            sourceTree = "<group>";
        }};
        000000000000000000000005 /* {app_name}.app */ = {{
            isa = PBXFileReference;
            explicitFileType = wrapper.application;
            includeInIndex = 0;
            path = "{app_name}.app";
            sourceTree = BUILT_PRODUCTS_DIR;
        }};
        000000000000000000000040 /* main.m */ = {{
            isa = PBXFileReference;
            lastKnownFileType = sourcecode.c.objc;
            path = main.m;
            sourceTree = "<group>";
        }};
        000000000000000000000041 /* data */ = {{
            isa = PBXFileReference;
            lastKnownFileType = folder;
            path = data;
            sourceTree = "<group>";
        }};
        000000000000000000000044 /* scripts */ = {{
            isa = PBXFileReference;
            lastKnownFileType = folder;
            path = scripts;
            sourceTree = "<group>";
        }};
        000000000000000000000042 /* libacacia_runtime.a */ = {{
            isa = PBXFileReference;
            lastKnownFileType = archive.ar;
            path = libacacia_runtime.a;
            sourceTree = "<group>";
        }};
        000000000000000000000043 /* Info.plist */ = {{
            isa = PBXFileReference;
            lastKnownFileType = text.plist.xml;
            path = Info.plist;
            sourceTree = "<group>";
        }};
        000000000000000000000060 /* Metal.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = Metal.framework;
            path = System/Library/Frameworks/Metal.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000061 /* QuartzCore.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = QuartzCore.framework;
            path = System/Library/Frameworks/QuartzCore.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000062 /* UIKit.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = UIKit.framework;
            path = System/Library/Frameworks/UIKit.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000063 /* Foundation.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = Foundation.framework;
            path = System/Library/Frameworks/Foundation.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000064 /* CoreFoundation.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = CoreFoundation.framework;
            path = System/Library/Frameworks/CoreFoundation.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000065 /* CoreGraphics.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = CoreGraphics.framework;
            path = System/Library/Frameworks/CoreGraphics.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000066 /* Security.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = Security.framework;
            path = System/Library/Frameworks/Security.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000067 /* AudioToolbox.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = AudioToolbox.framework;
            path = System/Library/Frameworks/AudioToolbox.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000068 /* CoreAudio.framework */ = {{
            isa = PBXFileReference;
            lastKnownFileType = wrapper.framework;
            name = CoreAudio.framework;
            path = System/Library/Frameworks/CoreAudio.framework;
            sourceTree = SDKROOT;
        }};
        000000000000000000000050 /* main.m in Sources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000040 /* main.m */;
        }};
        000000000000000000000051 /* libacacia_runtime.a in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000042 /* libacacia_runtime.a */;
        }};
        000000000000000000000052 /* data in Resources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000041 /* data */;
        }};
        000000000000000000000053 /* scripts in Resources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000044 /* scripts */;
        }};
        000000000000000000000070 /* Metal.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000060 /* Metal.framework */;
        }};
        000000000000000000000071 /* QuartzCore.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000061 /* QuartzCore.framework */;
        }};
        000000000000000000000072 /* UIKit.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000062 /* UIKit.framework */;
        }};
        000000000000000000000073 /* Foundation.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000063 /* Foundation.framework */;
        }};
        000000000000000000000074 /* CoreFoundation.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000064 /* CoreFoundation.framework */;
        }};
        000000000000000000000075 /* CoreGraphics.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000065 /* CoreGraphics.framework */;
        }};
        000000000000000000000076 /* Security.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000066 /* Security.framework */;
        }};
        000000000000000000000077 /* AudioToolbox.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000067 /* AudioToolbox.framework */;
        }};
        000000000000000000000078 /* CoreAudio.framework in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000068 /* CoreAudio.framework */;
        }};
        000000000000000000000010 /* Sources */ = {{
            isa = PBXSourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (000000000000000000000050 /* main.m in Sources */);
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000011 /* Frameworks */ = {{
            isa = PBXFrameworksBuildPhase;
            buildActionMask = 2147483647;
            files = (
                000000000000000000000051 /* libacacia_runtime.a in Frameworks */,
                000000000000000000000070 /* Metal.framework in Frameworks */,
                000000000000000000000071 /* QuartzCore.framework in Frameworks */,
                000000000000000000000072 /* UIKit.framework in Frameworks */,
                000000000000000000000073 /* Foundation.framework in Frameworks */,
                000000000000000000000074 /* CoreFoundation.framework in Frameworks */,
                000000000000000000000075 /* CoreGraphics.framework in Frameworks */,
                000000000000000000000076 /* Security.framework in Frameworks */,
                000000000000000000000077 /* AudioToolbox.framework in Frameworks */,
                000000000000000000000078 /* CoreAudio.framework in Frameworks */,
            );
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000012 /* Resources */ = {{
            isa = PBXResourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (
                000000000000000000000052 /* data in Resources */,
                000000000000000000000053 /* scripts in Resources */,
            );
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000020 /* Build configuration list for PBXProject */ = {{
            isa = XCConfigurationList;
            buildConfigurations = (
                000000000000000000000021 /* Debug */,
                000000000000000000000022 /* Release */,
            );
            defaultConfigurationIsVisible = 0;
            defaultConfigurationName = Release;
        }};
        000000000000000000000030 /* Build configuration list for PBXNativeTarget */ = {{
            isa = XCConfigurationList;
            buildConfigurations = (
                000000000000000000000031 /* Debug */,
                000000000000000000000032 /* Release */,
            );
            defaultConfigurationIsVisible = 0;
            defaultConfigurationName = Release;
        }};
        000000000000000000000021 /* Debug */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                SDKROOT = {sdkroot};
            }};
            name = Debug;
        }};
        000000000000000000000022 /* Release */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                SDKROOT = {sdkroot};
            }};
            name = Release;
        }};
        000000000000000000000031 /* Debug */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                CODE_SIGN_STYLE = Automatic;
                INFOPLIST_FILE = App/Info.plist;
                IPHONEOS_DEPLOYMENT_TARGET = 13.0;
                LIBRARY_SEARCH_PATHS = "$(PROJECT_DIR)/Libraries";
                OTHER_LDFLAGS = (
{other_ldflags}
                );
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = {sdkroot};
                SUPPORTED_PLATFORMS = {sdkroot};
                TARGETED_DEVICE_FAMILY = "1,2";
            }};
            name = Debug;
        }};
        000000000000000000000032 /* Release */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                CODE_SIGN_STYLE = Automatic;
                INFOPLIST_FILE = App/Info.plist;
                IPHONEOS_DEPLOYMENT_TARGET = 13.0;
                LIBRARY_SEARCH_PATHS = "$(PROJECT_DIR)/Libraries";
                OTHER_LDFLAGS = (
{other_ldflags}
                );
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = {sdkroot};
                SUPPORTED_PLATFORMS = {sdkroot};
                TARGETED_DEVICE_FAMILY = "1,2";
            }};
            name = Release;
        }};
    }};
    rootObject = 000000000000000000000001 /* Project object */;
}}
"#,
        app_name = app_name,
        bundle_id_suffix = bundle_id_suffix,
        sdkroot = sdkroot,
        other_ldflags = other_ldflags,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bundle_macos() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("test_exe");
        std::fs::write(&exe, "fake").unwrap();
        bundle_macos(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir
            .path()
            .join("TestGame.app/Contents/MacOS/TestGame")
            .exists());
        assert!(dir.path().join("TestGame.app/Contents/Info.plist").exists());
        assert!(dir.path().join("TestGame.app/Contents/Resources").exists());

        let plist =
            std::fs::read_to_string(dir.path().join("TestGame.app/Contents/Info.plist")).unwrap();
        assert!(plist.contains("<string>TestGame</string>"));
        assert!(plist.contains("com.acacia.testgame"));
    }

    #[test]
    fn test_bundle_windows() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("test_exe");
        std::fs::write(&exe, "fake").unwrap();
        bundle_windows(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir.path().join("TestGame/TestGame.exe").exists());
    }

    #[test]
    fn test_bundle_linux() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("test_exe");
        std::fs::write(&exe, "fake").unwrap();
        bundle_linux(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir.path().join("TestGame/TestGame").exists());
        assert!(dir.path().join("TestGame/launch.sh").exists());

        let script = std::fs::read_to_string(dir.path().join("TestGame/launch.sh")).unwrap();
        assert!(script.starts_with("#!/bin/sh"));
        assert!(script.contains("./TestGame"));
    }

    #[test]
    fn test_bundle_ios() {
        let dir = tempfile::tempdir().unwrap();
        let linked = dir.path().join("linked");
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(linked.join("libacacia_runtime.a"), "fake").unwrap();
        std::fs::create_dir_all(linked.join("data")).unwrap();
        std::fs::write(linked.join("data/catalog.bin"), "fake").unwrap();

        let out = dir.path().join("out");
        bundle_ios(&out, "TestGame", &linked, TargetPlatform::Ios).unwrap();

        let project = out.join("TestGame-ios");
        assert!(project.join("Libraries/libacacia_runtime.a").exists());
        assert!(project.join("Sources/main.m").exists());
        assert!(project.join("App/Info.plist").exists());
        // The Info.plist must declare a launch screen. Without `UILaunchScreen`,
        // iOS 13+ runs the app in compatibility mode: a letterboxed, fixed-size
        // window that does not fill the device screen and whose root view never
        // joins the touch responder chain, so `WindowEvent::Touch` never fires.
        let info_plist = std::fs::read_to_string(project.join("App/Info.plist")).unwrap();
        assert!(info_plist.contains("UILaunchScreen"));
        // iOS bundles are flat: assets stage at the project root so xcodebuild
        // copies them to `<App>.app/data`, not `<App>.app/Resources/data`
        // (the macOS layout MobileInstallation rejects).
        assert!(project.join("data/catalog.bin").exists());

        let pbxproj =
            std::fs::read_to_string(project.join("TestGame.xcodeproj/project.pbxproj")).unwrap();
        // Device target links against the device SDK.
        assert!(pbxproj.contains("SDKROOT = iphoneos;"));
        assert!(!pbxproj.contains("iphonesimulator"));
        // Every system framework the Rust static library needs to relink under
        // Xcode must appear both as a file reference and in the Frameworks phase.
        // This set is the one the linked iOS binary actually loads (verified
        // with `otool -L`): wgpu/Metal, winit/UIKit, audio, and their
        // dependencies.
        for framework in [
            "Metal.framework",
            "QuartzCore.framework",
            "UIKit.framework",
            "Foundation.framework",
            "CoreFoundation.framework",
            "CoreGraphics.framework",
            "Security.framework",
            "AudioToolbox.framework",
            "CoreAudio.framework",
        ] {
            assert!(
                pbxproj.contains(&format!("{framework} in Frameworks")),
                "{framework} missing from Frameworks build phase"
            );
            assert!(
                pbxproj.contains(&format!("path = System/Library/Frameworks/{framework};")),
                "{framework} missing a SDKROOT file reference"
            );
        }
        assert!(pbxproj.contains("libacacia_runtime.a in Frameworks"));
        // OTHER_LDFLAGS is emitted in pbxproj array form (one quoted flag each);
        // the objc runtime and iconv arrive as dylibs, not frameworks. With no
        // managed archive staged, only the base flags appear.
        assert!(pbxproj.contains("\"-lacacia_runtime\","));
        assert!(pbxproj.contains("\"-lobjc\","));
        assert!(pbxproj.contains("\"-liconv\","));
        assert!(!pbxproj.contains("-force_load"));
    }

    #[test]
    fn test_bundle_ios_simulator() {
        let dir = tempfile::tempdir().unwrap();
        let linked = dir.path().join("linked");
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(linked.join("libacacia_runtime.a"), "fake").unwrap();

        let out = dir.path().join("out");
        bundle_ios(&out, "TestGame", &linked, TargetPlatform::IosSimulator).unwrap();

        let project = out.join("TestGame-ios");
        // The simulator bundle is byte-identical to the device bundle except for
        // the SDK it links against: iphonesimulator, never iphoneos.
        assert!(project.join("Libraries/libacacia_runtime.a").exists());
        assert!(project.join("Sources/main.m").exists());

        let pbxproj =
            std::fs::read_to_string(project.join("TestGame.xcodeproj/project.pbxproj")).unwrap();
        assert!(pbxproj.contains("SDKROOT = iphonesimulator;"));
        assert!(pbxproj.contains("SUPPORTED_PLATFORMS = iphonesimulator;"));
        assert!(!pbxproj.contains("iphoneos"));
        // The same frameworks and runtime link regardless of SDK.
        assert!(pbxproj.contains("libacacia_runtime.a in Frameworks"));
        assert!(pbxproj.contains("Metal.framework in Frameworks"));
        assert!(pbxproj.contains("\"-lobjc\","));
        assert!(pbxproj.contains("\"-liconv\","));

        let readme = std::fs::read_to_string(project.join("README.txt")).unwrap();
        assert!(readme.contains("iphonesimulator"));
    }

    #[test]
    fn test_bundle_ios_statically_links_managed_archive() {
        let dir = tempfile::tempdir().unwrap();
        let linked = dir.path().join("linked");
        let scripts = linked.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(linked.join("libacacia_runtime.a"), "fake").unwrap();

        // A NativeAOT static build leaves the managed archive, a link manifest,
        // and runtime data (field_map.bin) under scripts/.
        std::fs::write(scripts.join("GameAssembly.a"), "managed").unwrap();
        std::fs::write(scripts.join("field_map.bin"), "fields").unwrap();
        let runtime_lib = dir.path().join("nuget/libSystem.Native.a");
        std::fs::create_dir_all(runtime_lib.parent().unwrap()).unwrap();
        std::fs::write(&runtime_lib, "runtime").unwrap();
        std::fs::write(
            scripts.join("aot-ios-link.manifest"),
            format!(
                "LIB:{}\nFRAMEWORK:Foundation\nSYSLIB:swiftCore\n",
                runtime_lib.display()
            ),
        )
        .unwrap();

        let out = dir.path().join("out");
        bundle_ios(&out, "TestGame", &linked, TargetPlatform::IosSimulator).unwrap();

        let project = out.join("TestGame-ios");
        // The managed archive and the runtime-pack library are staged for linking.
        assert!(project.join("Libraries/GameAssembly.a").exists());
        assert!(project.join("Libraries/libSystem.Native.a").exists());
        // Build inputs are pruned from the shipped resources, but runtime data stays.
        assert!(!project.join("scripts/GameAssembly.a").exists());
        assert!(!project.join("scripts/aot-ios-link.manifest").exists());
        assert!(project.join("scripts/field_map.bin").exists());

        let pbxproj =
            std::fs::read_to_string(project.join("TestGame.xcodeproj/project.pbxproj")).unwrap();
        assert!(pbxproj.contains("\"-force_load\","));
        assert!(pbxproj.contains("\"$(PROJECT_DIR)/Libraries/GameAssembly.a\","));
        assert!(pbxproj.contains("\"$(PROJECT_DIR)/Libraries/libSystem.Native.a\","));
        assert!(pbxproj.contains("\"-framework\","));
        assert!(pbxproj.contains("\"Foundation\","));
        assert!(pbxproj.contains("\"-lswiftCore\","));
        assert!(pbxproj.contains("\"-L/usr/lib/swift\","));
    }

    #[test]
    fn test_bundle_macos_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_macos(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
    }

    #[test]
    fn test_bundle_windows_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_windows(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
    }

    #[test]
    fn test_bundle_linux_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_linux(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
    }
}
