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
        let id = format!(
            "com.acacia.testgame{}",
            if tests { ".acaciatests" } else { "" }
        );
        let gradle =
            std::fs::read_to_string(output.join("TestGame-android/app/build.gradle")).unwrap();
        assert!(gradle.contains(&format!("applicationId = \"{id}\"")));
        let android = std::fs::read_to_string(
            output.join("TestGame-android/app/src/main/AndroidManifest.xml"),
        )
        .unwrap();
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
    let floor = crate::bundle::ios::IOS_DEPLOYMENT_TARGET;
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
    assert_eq!(
        error.kind,
        acacia_process_supervisor::ProcessRunErrorKind::Canceled
    );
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
        &BundleSection::default(),
        false,
    )
    .unwrap();

    let vendored =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bundle/android/gradle-wrapper");
    for (written, name) in [
        ("gradlew", "gradlew"),
        ("gradlew.bat", "gradlew.bat"),
        ("gradle/wrapper/gradle-wrapper.jar", "gradle-wrapper.jar"),
        (
            "gradle/wrapper/gradle-wrapper.properties",
            "gradle-wrapper.properties",
        ),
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
        let mode = std::fs::metadata(project.join("gradlew"))
            .unwrap()
            .permissions()
            .mode();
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
    assert_eq!(
        adb_android_sdk(&bin.join("adb")),
        Some(sdk.canonicalize().unwrap())
    );

    let standalone = root.path().join("Caskroom/android-platform-tools/37.0.2");
    std::fs::create_dir_all(standalone.join("platform-tools")).unwrap();
    std::fs::write(standalone.join("platform-tools/adb"), "adb").unwrap();
    assert_eq!(
        adb_android_sdk(&standalone.join("platform-tools/adb")),
        None
    );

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
        },
        ..BundleSection::default()
    };
    for tests in [false, true] {
        let output = root.path().join(if tests { "tests" } else { "shipping" });
        bundle_android(&output, "TestGame", &linked, &bundle, tests).unwrap();
        let manifest = std::fs::read_to_string(
            output.join("TestGame-android/app/src/main/AndroidManifest.xml"),
        )
        .unwrap();
        let record_audio = "<uses-permission android:name=\"android.permission.RECORD_AUDIO\" />";
        let internet = "<uses-permission android:name=\"android.permission.INTERNET\" />";
        assert_eq!(manifest.matches(record_audio).count(), 1);
        assert_eq!(manifest.matches(internet).count(), 1);
        assert!(manifest.find(record_audio).unwrap() < manifest.find("<application").unwrap());
    }
}
