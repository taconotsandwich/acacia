use crate::platform::TargetPlatform;
use acacia_project::manifest::{
    BundleIosSection, BundleNativeLibrary, BundleResource, BundleSection,
};

use super::*;

fn bundle_ios_without_declarations(
    output_dir: &std::path::Path,
    app_name: &str,
    linked_dir: &std::path::Path,
    target: TargetPlatform,
) -> Result<(), std::io::Error> {
    bundle_ios(
        output_dir,
        app_name,
        linked_dir,
        std::path::Path::new(""),
        &BundleSection::default(),
        target,
        false,
    )
}

#[test]
fn test_bundle_bare() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(linked.join("data")).unwrap();
    std::fs::write(linked.join("libacacia_host.a"), "staticlib").unwrap();
    std::fs::write(linked.join("acacia-runtime-linkcheck"), "linkcheck").unwrap();
    std::fs::write(linked.join("acacia_host.h"), "header").unwrap();
    std::fs::write(linked.join("data/content.image"), "image").unwrap();

    let output = dir.path().join("bundle");
    bundle_bare(&output, "BareGame", &linked).unwrap();

    let bundle = output.join("BareGame");
    assert_eq!(
        std::fs::read_to_string(bundle.join("libacacia_host.a")).unwrap(),
        "staticlib"
    );
    assert_eq!(
        std::fs::read_to_string(bundle.join("acacia-runtime-linkcheck")).unwrap(),
        "linkcheck"
    );
    assert_eq!(
        std::fs::read_to_string(bundle.join("acacia_host.h")).unwrap(),
        "header"
    );
    assert_eq!(
        std::fs::read_to_string(bundle.join("data/content.image")).unwrap(),
        "image"
    );
}

#[test]
fn test_bundle_bare_requires_the_staticlib() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(linked.join("data")).unwrap();
    std::fs::write(linked.join("acacia-runtime-linkcheck"), "linkcheck").unwrap();
    std::fs::write(linked.join("acacia_host.h"), "header").unwrap();
    std::fs::write(linked.join("data/content.image"), "image").unwrap();

    let error = bundle_bare(&dir.path().join("bundle"), "BareGame", &linked).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert_eq!(
        error.to_string(),
        "missing bare bundle artifact: libacacia_host.a"
    );
}

#[test]
fn test_bundle_macos() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("test_exe");
    std::fs::write(&exe, "fake").unwrap();
    bundle_macos(dir.path(), "TestGame", &exe, None, None, &|| false).unwrap();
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
    bundle_windows(dir.path(), "TestGame", &exe, None, &|| false).unwrap();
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
    bundle_linux(dir.path(), "TestGame", &exe, None).unwrap();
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
    bundle_ios_without_declarations(&out, "TestGame", &linked, TargetPlatform::Ios).unwrap();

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
    assert!(pbxproj.contains(
        "\"-force_load\",\n                    \"$(PROJECT_DIR)/Libraries/libacacia_runtime.a\","
    ));
    assert!(pbxproj.contains("\"-lobjc\","));
    assert!(pbxproj.contains("\"-liconv\","));
    assert!(pbxproj.contains(
        "\"$(DEVELOPER_DIR)/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/$(PLATFORM_NAME)\","
    ));
}

#[test]
fn test_bundle_ios_merges_declared_info_plist_keys_without_clobbering_required_keys() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "runtime").unwrap();
    let bundle = BundleSection {
        ios: BundleIosSection {
            info_plist: std::collections::HashMap::from([
                (
                    "NSCameraUsageDescription".to_string(),
                    toml::Value::String("Face tracking".to_string()),
                ),
                (
                    "CFBundleName".to_string(),
                    toml::Value::String("WrongName".to_string()),
                ),
            ]),
        },
        ..BundleSection::default()
    };

    let out = dir.path().join("out");
    bundle_ios(
        &out,
        "TestGame",
        &linked,
        dir.path(),
        &bundle,
        TargetPlatform::Ios,
        false,
    )
    .unwrap();

    let plist = std::fs::read_to_string(out.join("TestGame-ios/App/Info.plist")).unwrap();
    assert!(plist.contains("<key>NSCameraUsageDescription</key>"));
    assert!(plist.contains("<string>Face tracking</string>"));
    assert_eq!(plist.matches("<key>CFBundleName</key>").count(), 1);
    assert!(plist.contains("<string>TestGame</string>"));
    assert!(!plist.contains("WrongName"));
}

#[test]
fn test_bundle_ios_simulator() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "fake").unwrap();

    let out = dir.path().join("out");
    bundle_ios_without_declarations(&out, "TestGame", &linked, TargetPlatform::IosSimulator)
        .unwrap();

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
    bundle_ios_without_declarations(&out, "TestGame", &linked, TargetPlatform::IosSimulator)
        .unwrap();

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
fn test_bundle_ios_force_loads_declared_static_archives() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "runtime").unwrap();
    let native = dir.path().join("native");
    std::fs::create_dir_all(&native).unwrap();
    std::fs::write(native.join("libVision.a"), "vision").unwrap();
    let bundle = BundleSection {
        native_libraries: vec![BundleNativeLibrary {
            source: "native/libVision.a".to_string(),
            platforms: vec!["ios".to_string()],
        }],
        ..BundleSection::default()
    };

    let out = dir.path().join("out");
    bundle_ios(
        &out,
        "TestGame",
        &linked,
        dir.path(),
        &bundle,
        TargetPlatform::Ios,
        false,
    )
    .unwrap();

    let project = out.join("TestGame-ios");
    assert_eq!(
        std::fs::read_to_string(project.join("Libraries/libVision.a")).unwrap(),
        "vision"
    );
    let pbxproj =
        std::fs::read_to_string(project.join("TestGame.xcodeproj/project.pbxproj")).unwrap();
    assert!(pbxproj.contains("\"-force_load\","));
    assert!(pbxproj.contains("\"$(PROJECT_DIR)/Libraries/libVision.a\","));
}

#[test]
fn test_bundle_ios_skips_and_rejects_incompatible_native_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "runtime").unwrap();
    let skipped = BundleSection {
        native_libraries: vec![BundleNativeLibrary {
            source: "native/device-only.a".to_string(),
            platforms: vec!["ios".to_string()],
        }],
        ..BundleSection::default()
    };
    let out = dir.path().join("out");
    bundle_ios(
        &out,
        "TestGame",
        &linked,
        dir.path(),
        &skipped,
        TargetPlatform::IosSimulator,
        false,
    )
    .unwrap();
    assert!(!out.join("TestGame-ios/Libraries/device-only.a").exists());

    let dylib = dir.path().join("native/libVision.dylib");
    std::fs::create_dir_all(dylib.parent().unwrap()).unwrap();
    std::fs::write(&dylib, "dynamic").unwrap();
    let rejected = BundleSection {
        native_libraries: vec![BundleNativeLibrary {
            source: "native/libVision.dylib".to_string(),
            platforms: vec!["ios".to_string()],
        }],
        ..BundleSection::default()
    };
    let error = bundle_ios(
        &out,
        "TestGame",
        &linked,
        dir.path(),
        &rejected,
        TargetPlatform::Ios,
        false,
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("static .a archive"));
}

#[test]
fn test_bundle_ios_stages_declared_resources_at_the_app_root() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "runtime").unwrap();
    let model = dir.path().join("models/face.mlmodelc");
    std::fs::create_dir_all(&model).unwrap();
    std::fs::write(model.join("model.mil"), "model").unwrap();
    let bundle = BundleSection {
        resources: vec![
            BundleResource {
                source: "models/face.mlmodelc".to_string(),
                destination: Some("Models/yolo/face.mlmodelc".to_string()),
                platforms: vec!["ios".to_string()],
            },
            BundleResource {
                source: "models/macos-only.bundle".to_string(),
                destination: None,
                platforms: vec!["macos".to_string()],
            },
        ],
        ..BundleSection::default()
    };

    let out = dir.path().join("out");
    bundle_ios(
        &out,
        "TestGame",
        &linked,
        dir.path(),
        &bundle,
        TargetPlatform::Ios,
        false,
    )
    .unwrap();

    let project = out.join("TestGame-ios");
    assert_eq!(
        std::fs::read_to_string(
            project.join("BundleResources/Models/yolo/face.mlmodelc/model.mil")
        )
        .unwrap(),
        "model"
    );
    let pbxproj =
        std::fs::read_to_string(project.join("TestGame.xcodeproj/project.pbxproj")).unwrap();
    assert!(pbxproj.contains("name = \"Models\";"));
    assert!(pbxproj.contains("path = \"BundleResources/Models\";"));
    assert!(pbxproj.contains("bundled resource in Resources"));
    assert!(!pbxproj.contains("macos-only.bundle"));
}

#[test]
fn test_bundle_ios_rejects_resources_that_collide_with_generated_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let linked = dir.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "runtime").unwrap();
    std::fs::write(dir.path().join("settings.bin"), "settings").unwrap();
    for destination in [
        "data/settings.bin",
        "DATA/settings.bin",
        "info.plist",
        "testgame",
    ] {
        let bundle = BundleSection {
            resources: vec![BundleResource {
                source: "settings.bin".to_string(),
                destination: Some(destination.to_string()),
                platforms: vec!["ios".to_string()],
            }],
            ..BundleSection::default()
        };

        let error = bundle_ios(
            &dir.path().join("out"),
            "TestGame",
            &linked,
            dir.path(),
            &bundle,
            TargetPlatform::Ios,
            false,
        )
        .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("generated app payload"));
        assert!(error
            .to_string()
            .contains(destination.split('/').next().unwrap()));
    }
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

    bundle_android(&out, "Test Game", &linked, false).unwrap();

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
    assert!(app_gradle.contains("targetSdk 36"));
    // The image installs only the pinned build-tools.
    let build_tools = include_str!("../../../../../.config/dev-tools.toml")
        .lines()
        .find_map(|line| line.strip_prefix("android-build-tools = "))
        .unwrap();
    assert!(app_gradle.contains(&format!("buildToolsVersion {build_tools}")));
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
    let previous = out.join("TestGame-android/app/src/main/jniLibs/arm64-v8a/libacacia_runtime.so");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();

    let error = bundle_android(&out, "TestGame", &linked, false).unwrap_err();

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
    let result = bundle_macos(dir.path(), "TestGame", &exe, None, None, &|| false);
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
    let result = bundle_windows(dir.path(), "TestGame", &exe, None, &|| false);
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
    let result = bundle_linux(dir.path(), "TestGame", &exe, None);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}

mod ios_scene;
#[path = "mobile.rs"]
mod mobile;
