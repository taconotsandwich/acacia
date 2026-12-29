use super::*;

#[test]
fn mobile_test_bundles_use_separate_ids_and_keep_production_assets() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(linked.join("data")).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "native static library").unwrap();
    std::fs::write(linked.join("libacacia_runtime.so"), "native shared library").unwrap();
    std::fs::write(linked.join("data/catalog.bin"), "packed project assets").unwrap();
    for tests in [false, true] {
        let output = root.path().join(if tests { "tests" } else { "shipping" });
        bundle_android(
            &output,
            "TestGame",
            &linked,
            root.path(),
            &BundleSection::default(),
            tests,
        )
        .unwrap();
        bundle_ios(
            &output,
            "TestGame",
            &linked,
            root.path(),
            &BundleSection::default(),
            TargetPlatform::IosSimulator,
            tests,
        )
        .unwrap();
        let id = format!("com.acacia.testgame{}", if tests { ".acaciatests" } else { "" });
        let gradle = std::fs::read_to_string(output.join("TestGame-android/app/build.gradle")).unwrap();
        assert!(gradle.contains(&format!("applicationId = \"{id}\"")));
        let android =
            std::fs::read_to_string(output.join("TestGame-android/app/src/main/AndroidManifest.xml")).unwrap();
        assert_eq!(android.contains("android.permission.INTERNET"), tests);
        let ios = output.join("TestGame-ios");
        let plist = plist::Value::from_file(ios.join("App/Info.plist")).unwrap();
        assert_eq!(
            plist.as_dictionary().unwrap()["CFBundleIdentifier"].as_string(),
            Some(id.as_str())
        );
        assert_eq!(
            std::fs::read_to_string(ios.join("data/catalog.bin")).unwrap(),
            "packed project assets"
        );
        let main = std::fs::read_to_string(ios.join("Sources/main.m")).unwrap();
        assert_eq!(main.contains("UIApplicationMain"), tests);
    }
}

#[test]
fn ios_bundles_pin_one_deployment_target_in_project_and_plist() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(linked.join("data")).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "native static library").unwrap();
    std::fs::write(linked.join("data/catalog.bin"), "packed project assets").unwrap();
    let output = root.path().join("shipping");
    bundle_ios(
        &output,
        "TestGame",
        &linked,
        root.path(),
        &BundleSection::default(),
        TargetPlatform::IosSimulator,
        false,
    )
    .unwrap();
    let ios = output.join("TestGame-ios");
    let floor = acacia_project::platform::IOS_MIN_OS_VERSION;
    let project = std::fs::read_to_string(ios.join("TestGame.xcodeproj/project.pbxproj")).unwrap();
    assert_eq!(
        project
            .matches(&format!("IPHONEOS_DEPLOYMENT_TARGET = {floor};"))
            .count(),
        2
    );
    let plist = plist::Value::from_file(ios.join("App/Info.plist")).unwrap();
    assert_eq!(
        plist.as_dictionary().unwrap()["MinimumOSVersion"].as_string(),
        Some(floor)
    );
    // The window scene reads `UIWindowSceneGeometry.coordinateSpace`, which
    // iOS 26 added; an older floor would install where that selector is missing.
    assert_eq!(floor, "26.0");
}

#[test]
fn canceled_mobile_assembly_does_not_resolve_tools_or_create_a_project() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("missing");
    let error = assemble_mobile_application(
        &project,
        "TestGame",
        TargetPlatform::Android,
        crate::BuildProfile::Dev,
        None,
        &|| true,
    )
    .unwrap_err();
    let crate::BuildError::Process(error) = error else {
        panic!("expected typed cancellation");
    };
    assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Canceled);
    assert!(error.cleanup_complete);
    assert!(!project.exists());
}

#[test]
fn android_bundles_rewrite_the_vendored_gradle_wrapper() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.so"), "native shared library").unwrap();
    let output = root.path().join("out");
    let project = output.join("TestGame-android");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("gradlew"), "stale").unwrap();

    bundle_android(
        &output,
        "TestGame",
        &linked,
        root.path(),
        &BundleSection::default(),
        false,
    )
    .unwrap();

    let vendored = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bundle/android/gradle-wrapper");
    for (written, name) in [
        ("gradlew", "gradlew"),
        ("gradlew.bat", "gradlew.bat"),
        ("gradle/wrapper/gradle-wrapper.jar", "gradle-wrapper.jar"),
        ("gradle/wrapper/gradle-wrapper.properties", "gradle-wrapper.properties"),
    ] {
        assert_eq!(
            std::fs::read(project.join(written)).unwrap(),
            std::fs::read(vendored.join(name)).unwrap(),
            "{written}"
        );
    }
    assert!(project.join(crate::bundle::GRADLE_WRAPPER).is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(project.join("gradlew")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
}

#[cfg(unix)]
#[test]
fn adb_names_the_sdk_that_installed_it() {
    use crate::bundle::android::adb_android_sdk;

    let root = tempfile::tempdir().unwrap();
    let sdk = root.path().join("tools/android-sdk");
    std::fs::create_dir_all(sdk.join("platform-tools")).unwrap();
    std::fs::create_dir_all(sdk.join("licenses")).unwrap();
    std::fs::write(sdk.join("platform-tools/adb"), "adb").unwrap();
    let bin = root.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(sdk.join("platform-tools/adb"), bin.join("adb")).unwrap();
    assert_eq!(adb_android_sdk(&bin.join("adb")), Some(sdk.canonicalize().unwrap()));

    let standalone = root.path().join("Caskroom/android-platform-tools/37.0.2");
    std::fs::create_dir_all(standalone.join("platform-tools")).unwrap();
    std::fs::write(standalone.join("platform-tools/adb"), "adb").unwrap();
    assert_eq!(adb_android_sdk(&standalone.join("platform-tools/adb")), None);

    let distribution = root.path().join("usr/bin");
    std::fs::create_dir_all(&distribution).unwrap();
    std::fs::create_dir_all(root.path().join("usr/licenses")).unwrap();
    std::fs::write(distribution.join("adb"), "adb").unwrap();
    assert_eq!(adb_android_sdk(&distribution.join("adb")), None);
}

#[test]
fn android_bundles_declare_manifest_permissions_once() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.so"), "native shared library").unwrap();
    let bundle = BundleSection {
        android: BundleAndroidSection {
            permissions: vec![
                "android.permission.RECORD_AUDIO".to_string(),
                "android.permission.INTERNET".to_string(),
            ],
            ..Default::default()
        },
        ..BundleSection::default()
    };
    for tests in [false, true] {
        let output = root.path().join(if tests { "tests" } else { "shipping" });
        bundle_android(&output, "TestGame", &linked, root.path(), &bundle, tests).unwrap();
        let manifest =
            std::fs::read_to_string(output.join("TestGame-android/app/src/main/AndroidManifest.xml")).unwrap();
        let record_audio = "<uses-permission android:name=\"android.permission.RECORD_AUDIO\" />";
        let internet = "<uses-permission android:name=\"android.permission.INTERNET\" />";
        assert_eq!(manifest.matches(record_audio).count(), 1);
        assert_eq!(manifest.matches(internet).count(), 1);
        assert!(manifest.find(record_audio).unwrap() < manifest.find("<application").unwrap());
    }
}

#[test]
fn android_project_activity_sources_are_staged_and_stale_sources_are_removed() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.so"), "runtime").unwrap();
    std::fs::create_dir_all(root.path().join("platform/android")).unwrap();
    let source = "package com.example; public class SongActivity extends android.app.NativeActivity {}";
    std::fs::write(root.path().join("platform/android/SongActivity.java"), source).unwrap();
    let bundle = BundleSection {
        android: BundleAndroidSection {
            activity: Some("com.example.SongActivity".into()),
            java_sources: vec!["platform/android/SongActivity.java".into()],
            ..Default::default()
        },
        ..Default::default()
    };
    let output = root.path().join("out");
    bundle_android(&output, "Songs", &linked, root.path(), &bundle, false).unwrap();
    let project = output.join("Songs-android");
    let staged = project.join("app/src/main/project-java/platform/android/SongActivity.java");
    assert_eq!(std::fs::read_to_string(&staged).unwrap(), source);
    let manifest = std::fs::read_to_string(project.join("app/src/main/AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("android:name=\"com.example.SongActivity\""));
    assert!(manifest.contains("android:value=\"acacia_runtime\""));
    let gradle = std::fs::read_to_string(project.join("app/build.gradle")).unwrap();
    assert!(gradle.contains("sourceSets.main.java.srcDirs += \"src/main/project-java\""));
    bundle_android(&output, "Songs", &linked, root.path(), &BundleSection::default(), false).unwrap();
    assert!(!staged.exists());
    assert!(
        project
            .join("app/src/main/java/com/acacia/audio/AudioFocus.java")
            .is_file()
    );
}

#[test]
fn android_invalid_project_sources_fail_before_replacing_previous_files() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.so"), "runtime").unwrap();
    let output = root.path().join("out");
    let previous = output.join("Songs-android/app/src/main/project-java/Previous.java");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "keep").unwrap();
    for source in ["../Outside.java", "/Outside.java", "not-java.txt"] {
        let bundle = BundleSection {
            android: BundleAndroidSection {
                java_sources: vec![source.into()],
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(bundle_android(&output, "Songs", &linked, root.path(), &bundle, false).is_err());
        assert_eq!(std::fs::read_to_string(&previous).unwrap(), "keep");
    }
    let bundle = BundleSection {
        android: BundleAndroidSection {
            activity: Some("com.example.\"bad".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(bundle_android(&output, "Songs", &linked, root.path(), &bundle, false).is_err());
    assert_eq!(std::fs::read_to_string(&previous).unwrap(), "keep");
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

    bundle_android(&out, "Test Game", &linked, dir.path(), &BundleSection::default(), false).unwrap();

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
    assert!(app_gradle.contains("namespace = \"com.acacia.test_game\""));
    assert!(app_gradle.contains("minSdk = 26"));
    assert!(app_gradle.contains("compileSdk = 37\n"));
    assert!(app_gradle.contains("compileSdkMinor = 2\n"));
    assert!(app_gradle.contains("targetSdk = 37"));
    assert!(app_gradle.contains("buildToolsVersion = \"37.0.0\""));
    assert!(app_gradle.contains("enableKotlin = false"));
    let android_manifest = std::fs::read_to_string(main.join("AndroidManifest.xml")).unwrap();
    assert!(android_manifest.contains("android.app.NativeActivity"));
    assert!(android_manifest.contains("android:hasCode=\"true\""));
    assert!(main.join("java/com/acacia/audio/AudioFocus.java").is_file());
    assert!(main.join("java/com/acacia/audio/AudioDevices.java").is_file());
    assert!(main.join("java/com/acacia/audio/MidiConnection.java").is_file());
    assert!(main.join("java/com/acacia/audio/MidiDeviceOwner.java").is_file());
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

    let error = bundle_android(&out, "TestGame", &linked, dir.path(), &BundleSection::default(), false).unwrap_err();

    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert_eq!(error.to_string(), "missing Android runtime .so");
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}

#[test]
fn android_bundle_configures_opt_in_release_debug_signing() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.so"), "runtime").unwrap();
    let out = root.path().join("out");
    bundle_android(
        &out,
        "BenchGame",
        &linked,
        root.path(),
        &BundleSection::default(),
        false,
    )
    .unwrap();
    let gradle = std::fs::read_to_string(out.join("BenchGame-android/app/build.gradle")).unwrap();
    assert!(
        gradle.contains("if (project.hasProperty(\"acaciaDebugSignRelease\"))"),
        "expected opt-in release debug signing guard in app/build.gradle:\n{gradle}"
    );
    assert!(
        gradle.contains("signingConfig = signingConfigs.getByName(\"debug\")"),
        "expected debug signingConfig assignment in app/build.gradle:\n{gradle}"
    );
}

#[cfg(unix)]
#[test]
fn android_release_assembly_passes_release_task_and_finds_release_apk() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("BenchGame-android");
    std::fs::create_dir_all(&project).unwrap();
    let args_log = root.path().join("gradlew-args.txt");
    let wrapper = project.join(crate::bundle::GRADLE_WRAPPER);
    let script = format!(
        "#!/bin/sh\n\
         printf '%s\\n' \"$@\" > \"{}\"\n\
         for arg in \"$@\"; do\n\
           case \"$arg\" in\n\
             assembleRelease)\n\
               mkdir -p \"$2/app/build/outputs/apk/release\"\n\
               printf 'release-apk' > \"$2/app/build/outputs/apk/release/app-release.apk\"\n\
               ;;\n\
             assembleDebug)\n\
               mkdir -p \"$2/app/build/outputs/apk/debug\"\n\
               printf 'debug-apk' > \"$2/app/build/outputs/apk/debug/app-debug.apk\"\n\
               ;;\n\
           esac\n\
         done\n",
        args_log.display()
    );
    std::fs::write(&wrapper, script).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();

    let dev_apk = assemble_mobile_application(
        &project,
        "BenchGame",
        TargetPlatform::Android,
        crate::BuildProfile::Dev,
        None,
        &|| false,
    )
    .unwrap();
    assert!(dev_apk.ends_with("app/build/outputs/apk/debug/app-debug.apk"));
    let dev_args = std::fs::read_to_string(&args_log).unwrap();
    assert!(dev_args.lines().any(|line| line == "assembleDebug"), "{dev_args}");
    assert!(
        !dev_args.lines().any(|line| line == "-PacaciaDebugSignRelease"),
        "{dev_args}"
    );

    let release_apk = assemble_mobile_application(
        &project,
        "BenchGame",
        TargetPlatform::Android,
        crate::BuildProfile::Release,
        None,
        &|| false,
    )
    .unwrap();
    assert!(
        release_apk.ends_with("app/build/outputs/apk/release/app-release.apk"),
        "expected release APK path, got {}",
        release_apk.display()
    );
    let release_args = std::fs::read_to_string(&args_log).unwrap();
    assert!(
        release_args.lines().any(|line| line == "assembleRelease"),
        "expected assembleRelease arg, got:\n{release_args}"
    );
    assert!(
        release_args.lines().any(|line| line == "-PacaciaDebugSignRelease"),
        "expected -PacaciaDebugSignRelease arg, got:\n{release_args}"
    );
}
