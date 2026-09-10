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
        bundle_android(&output, "TestGame", &linked, tests).unwrap();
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
        assert!(gradle.contains(&format!("applicationId \"{id}\"")));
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
