use std::path::{Path, PathBuf};

mod android;
mod ios;

pub use android::{bundle_android, resolve_android_sdk};
pub use ios::bundle_ios;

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

pub fn sanitize_identifier(value: &str) -> String {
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

#[cfg(test)]
mod tests {
    use crate::platform::TargetPlatform;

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
