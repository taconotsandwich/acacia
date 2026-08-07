use std::path::{Path, PathBuf};

mod android;
mod desktop;
mod ios;

pub use android::{bundle_android, resolve_android_sdk};
pub use desktop::{bundle_linux, bundle_macos, bundle_windows};
pub use ios::bundle_ios;

fn executable_parent_payload(executable: &Path) -> PathBuf {
    executable
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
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
        if entry.file_type()?.is_dir() {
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
        if entry.file_type()?.is_dir() {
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
        std::fs::create_dir_all(dir.path().join("TestGame/data")).unwrap();
        std::fs::write(dir.path().join("TestGame/data/stale.bin"), "stale").unwrap();
        bundle_windows(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir.path().join("TestGame/TestGame.exe").exists());
        assert!(!dir.path().join("TestGame/data/stale.bin").exists());
    }

    #[test]
    fn test_bundle_linux() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("test_exe");
        std::fs::write(&exe, "fake").unwrap();
        std::fs::create_dir_all(dir.path().join("TestGame/data")).unwrap();
        std::fs::write(dir.path().join("TestGame/data/stale.bin"), "stale").unwrap();
        bundle_linux(dir.path(), "TestGame", &exe).unwrap();
        assert!(dir.path().join("TestGame/TestGame").exists());
        assert!(dir.path().join("TestGame/launch.sh").exists());
        assert!(!dir.path().join("TestGame/data/stale.bin").exists());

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
    fn test_bundle_android() {
        let dir = tempfile::tempdir().unwrap();
        let linked = dir.path().join("linked");
        let scripts = linked.join("scripts");
        std::fs::create_dir_all(linked.join("data/nested")).unwrap();
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(linked.join("libacacia_runtime.so"), "runtime").unwrap();
        std::fs::write(linked.join("data/catalog.bin"), "catalog").unwrap();
        std::fs::write(linked.join("data/nested/asset.bin"), "asset").unwrap();
        std::fs::write(scripts.join("GameAssembly.so"), "managed").unwrap();
        std::fs::write(scripts.join("field_map.bin"), "fields").unwrap();
        std::fs::write(scripts.join("GameAssembly.so.dbg"), "debug").unwrap();
        std::fs::write(scripts.join("GameAssembly.pdb"), "symbols").unwrap();
        std::fs::write(scripts.join("Acacia.Engine.xml"), "docs").unwrap();

        let out = dir.path().join("out");
        let project = out.join("Test Game-android");
        let main = project.join("app/src/main");
        std::fs::create_dir_all(main.join("jniLibs/arm64-v8a")).unwrap();
        std::fs::create_dir_all(main.join("assets/scripts")).unwrap();
        std::fs::create_dir_all(project.join("app/build")).unwrap();
        std::fs::write(main.join("jniLibs/arm64-v8a/libobsolete.so"), "obsolete").unwrap();
        std::fs::write(main.join("assets/scripts/stale.bin"), "stale").unwrap();
        std::fs::write(project.join("app/build/preserved.bin"), "gradle").unwrap();

        bundle_android(&out, "Test Game", &linked).unwrap();

        let jni = main.join("jniLibs/arm64-v8a");
        let assets = main.join("assets");
        assert_eq!(
            std::fs::read_to_string(jni.join("libacacia_runtime.so")).unwrap(),
            "runtime"
        );
        assert_eq!(
            std::fs::read_to_string(jni.join("libacacia_managed_scripts.so")).unwrap(),
            "managed"
        );
        assert!(!jni.join("libobsolete.so").exists());
        assert_eq!(
            std::fs::read_to_string(assets.join("data/catalog.bin")).unwrap(),
            "catalog"
        );
        assert_eq!(
            std::fs::read_to_string(assets.join("data/nested/asset.bin")).unwrap(),
            "asset"
        );
        assert_eq!(
            std::fs::read_to_string(assets.join("scripts/field_map.bin")).unwrap(),
            "fields"
        );
        assert!(!assets.join("scripts/stale.bin").exists());
        assert!(!assets.join("scripts/GameAssembly.so").exists());
        assert!(!assets.join("scripts/GameAssembly.so.dbg").exists());
        assert!(!assets.join("scripts/GameAssembly.pdb").exists());
        assert!(!assets.join("scripts/Acacia.Engine.xml").exists());
        assert_eq!(
            std::fs::read_to_string(project.join("app/build/preserved.bin")).unwrap(),
            "gradle"
        );

        let manifest = std::fs::read_to_string(assets.join("acacia_asset_manifest.txt")).unwrap();
        assert_eq!(
            manifest,
            "data/catalog.bin\ndata/nested/asset.bin\nscripts/field_map.bin"
        );

        let app_gradle = std::fs::read_to_string(project.join("app/build.gradle")).unwrap();
        assert!(app_gradle.contains("namespace \"com.acacia.test_game\""));
        assert!(app_gradle.contains("minSdk 26"));
        assert!(app_gradle.contains("targetSdk 35"));
        let android_manifest = std::fs::read_to_string(main.join("AndroidManifest.xml")).unwrap();
        assert!(android_manifest.contains("android.app.NativeActivity"));
        assert!(android_manifest.contains("android:hasCode=\"false\""));
        assert!(android_manifest.contains("android:value=\"acacia_runtime\""));
    }

    #[test]
    fn test_bundle_android_missing_runtime_preserves_previous_payload() {
        let dir = tempfile::tempdir().unwrap();
        let linked = dir.path().join("linked");
        std::fs::create_dir_all(&linked).unwrap();
        let out = dir.path().join("out");
        let previous =
            out.join("TestGame-android/app/src/main/jniLibs/arm64-v8a/libacacia_runtime.so");
        std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
        std::fs::write(&previous, "last-good").unwrap();

        let error = bundle_android(&out, "TestGame", &linked).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert_eq!(error.to_string(), "missing Android runtime .so");
        assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
    }

    #[test]
    fn test_bundle_macos_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let previous = dir.path().join("TestGame.app/previous.txt");
        std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
        std::fs::write(&previous, "last-good").unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_macos(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
    }

    #[test]
    fn test_bundle_windows_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let previous = dir.path().join("TestGame/previous.txt");
        std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
        std::fs::write(&previous, "last-good").unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_windows(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
    }

    #[test]
    fn test_bundle_linux_missing_executable() {
        let dir = tempfile::tempdir().unwrap();
        let previous = dir.path().join("TestGame/previous.txt");
        std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
        std::fs::write(&previous, "last-good").unwrap();
        let exe = dir.path().join("nonexistent");
        let result = bundle_linux(dir.path(), "TestGame", &exe);
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
    }
}
