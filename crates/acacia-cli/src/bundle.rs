use std::path::{Path, PathBuf};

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

pub fn bundle_webgpu(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(output_dir)?;
    copy_files_with_ext(linked_dir, output_dir, "wasm")?;
    copy_files_with_ext(linked_dir, output_dir, "js")?;
    copy_optional_dir(&linked_dir.join("data"), &output_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &output_dir.join("scripts"))?;

    let wasm = first_file_with_ext(output_dir, "wasm")
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| "acacia-runtime.wasm".to_string());

    let loader = format!(
        r#"const statusEl = document.getElementById("status");

function setStatus(message) {{
  if (statusEl) {{
    statusEl.textContent = message;
  }}
}}

async function start() {{
  if (!("gpu" in navigator)) {{
    setStatus("WebGPU is required to run {app_name}.");
    throw new Error("WebGPU is not available in this browser");
  }}

  const response = await fetch("{wasm}");
  if (!response.ok) {{
    throw new Error(`failed to fetch runtime wasm: ${{response.status}}`);
  }}

  const bytes = await response.arrayBuffer();
  await WebAssembly.instantiate(bytes, {{}});
  setStatus("{app_name} loaded.");
}}

start().catch((error) => {{
  console.error(error);
  setStatus(error.message);
}});
"#,
        app_name = app_name,
        wasm = wasm,
    );
    std::fs::write(output_dir.join("loader.js"), loader)?;

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{app_name}</title>
  <style>
    html, body {{
      margin: 0;
      width: 100%;
      height: 100%;
      background: #050609;
      color: #f5f7fb;
      font-family: system-ui, sans-serif;
    }}
    #status {{
      position: fixed;
      left: 16px;
      bottom: 16px;
      font-size: 14px;
      color: #c8d0dc;
    }}
    canvas {{
      display: block;
      width: 100vw;
      height: 100vh;
    }}
  </style>
</head>
<body>
  <canvas id="acacia-canvas"></canvas>
  <div id="status">Loading {app_name}...</div>
  <script type="module" src="./loader.js"></script>
</body>
</html>
"#,
        app_name = app_name,
    );
    std::fs::write(output_dir.join("index.html"), html)?;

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

    std::fs::create_dir_all(&jni_dir)?;
    std::fs::create_dir_all(&assets_dir)?;

    let native_lib =
        find_named_or_ext(linked_dir, "libacacia_runtime.so", "so").ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing Android runtime .so")
        })?;
    std::fs::copy(native_lib, jni_dir.join("libacacia_runtime.so"))?;
    copy_optional_dir(&linked_dir.join("data"), &assets_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &assets_dir.join("scripts"))?;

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
        android:extractNativeLibs="true"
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

    Ok(())
}

pub fn bundle_ios(
    output_dir: &Path,
    app_name: &str,
    linked_dir: &Path,
) -> Result<(), std::io::Error> {
    let project_dir = output_dir.join(format!("{app_name}-ios"));
    let app_dir = project_dir.join("App");
    let libraries_dir = project_dir.join("Libraries");
    let sources_dir = project_dir.join("Sources");
    let resources_dir = project_dir.join("Resources");
    let xcodeproj_dir = project_dir.join(format!("{app_name}.xcodeproj"));

    std::fs::create_dir_all(&app_dir)?;
    std::fs::create_dir_all(&libraries_dir)?;
    std::fs::create_dir_all(&sources_dir)?;
    std::fs::create_dir_all(&resources_dir)?;
    std::fs::create_dir_all(&xcodeproj_dir)?;

    let runtime = find_named_or_ext(linked_dir, "libacacia_runtime.a", "a").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "missing iOS runtime static library",
        )
    })?;
    std::fs::copy(runtime, libraries_dir.join("libacacia_runtime.a"))?;
    copy_optional_dir(&linked_dir.join("data"), &resources_dir.join("data"))?;
    copy_optional_dir(&linked_dir.join("scripts"), &resources_dir.join("scripts"))?;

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
</dict>
</plist>
"#,
            app_name = app_name,
            id = sanitize_identifier(app_name),
        ),
    )?;
    std::fs::write(
        xcodeproj_dir.join("project.pbxproj"),
        ios_pbxproj(app_name, &sanitize_identifier(app_name)),
    )?;
    std::fs::write(
        project_dir.join("README.txt"),
        "This bundle contains an Xcode project, the Acacia iOS runtime static library, Objective-C entrypoint, Info.plist, and staged resources. Use Xcode signing to produce an installable IPA.\n",
    )?;

    Ok(())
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

fn copy_files_with_ext(src_dir: &Path, dst_dir: &Path, ext: &str) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst_dir)?;
    for file in collect_files(src_dir)? {
        if file.extension().and_then(|value| value.to_str()) == Some(ext) {
            if let Some(name) = file.file_name() {
                std::fs::copy(&file, dst_dir.join(name))?;
            }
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

fn first_file_with_ext(dir: &Path, ext: &str) -> Option<PathBuf> {
    collect_files(dir).ok().and_then(|files| {
        files
            .into_iter()
            .find(|path| path.extension().and_then(|value| value.to_str()) == Some(ext))
    })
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

fn sanitize_identifier(value: &str) -> String {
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

fn ios_pbxproj(app_name: &str, bundle_id_suffix: &str) -> String {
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
                000000000000000000000004 /* Products */,
            );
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
            children = (000000000000000000000041 /* Resources */);
            path = Resources;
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
        000000000000000000000041 /* Resources */ = {{
            isa = PBXFileReference;
            lastKnownFileType = folder;
            path = .;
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
        000000000000000000000050 /* main.m in Sources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000040 /* main.m */;
        }};
        000000000000000000000051 /* libacacia_runtime.a in Frameworks */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000042 /* libacacia_runtime.a */;
        }};
        000000000000000000000052 /* Resources in Resources */ = {{
            isa = PBXBuildFile;
            fileRef = 000000000000000000000041 /* Resources */;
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
            files = (000000000000000000000051 /* libacacia_runtime.a in Frameworks */);
            runOnlyForDeploymentPostprocessing = 0;
        }};
        000000000000000000000012 /* Resources */ = {{
            isa = PBXResourcesBuildPhase;
            buildActionMask = 2147483647;
            files = (000000000000000000000052 /* Resources in Resources */);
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
                SDKROOT = iphoneos;
            }};
            name = Debug;
        }};
        000000000000000000000022 /* Release */ = {{
            isa = XCBuildConfiguration;
            buildSettings = {{
                SDKROOT = iphoneos;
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
                OTHER_LDFLAGS = "-lacacia_runtime";
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = iphoneos;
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
                OTHER_LDFLAGS = "-lacacia_runtime";
                PRODUCT_BUNDLE_IDENTIFIER = com.acacia.{bundle_id_suffix};
                PRODUCT_NAME = "{app_name}";
                SDKROOT = iphoneos;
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
