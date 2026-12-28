use super::*;

#[test]
fn bundle_declarations_parse_all_supported_blocks() {
    let manifest = parse_test_manifest(
        r#"
[[bundle.native_library]]
source = "native/AliasVision/.build/arm64-apple-macosx/release/libAliasVision.dylib"
platforms = ["macos"]

[[bundle.resource]]
source = "native/AliasVision/Models/yolo/yolov11n-face.mlmodelc"
destination = "Models/yolo/yolov11n-face.mlmodelc"
platforms = ["macos", "ios"]

[bundle.macos]
entitlements = "native/AliasVision/Alias.entitlements"

[bundle.macos.info_plist]
NSCameraUsageDescription = "Alias uses the camera to let the character follow your face."
LSUIElement = true

[bundle.ios.info_plist]
NSCameraUsageDescription = "Alias uses the camera to follow your face on iPhone."

[bundle.android]
permissions = ["android.permission.CAMERA"]
activity = "com.example.SongActivity"
java_sources = ["platform/android/SongActivity.java"]
"#,
    );

    assert_eq!(
        manifest.bundle.native_libraries,
        vec![BundleNativeLibrary {
            source: "native/AliasVision/.build/arm64-apple-macosx/release/libAliasVision.dylib".to_string(),
            platforms: vec!["macos".to_string()],
        }]
    );
    assert_eq!(
        manifest.bundle.resources,
        vec![BundleResource {
            source: "native/AliasVision/Models/yolo/yolov11n-face.mlmodelc".to_string(),
            destination: Some("Models/yolo/yolov11n-face.mlmodelc".to_string()),
            platforms: vec!["macos".to_string(), "ios".to_string()],
        }]
    );
    assert_eq!(
        manifest.bundle.macos.entitlements.as_deref(),
        Some("native/AliasVision/Alias.entitlements")
    );
    assert_eq!(
        manifest.bundle.macos.info_plist["NSCameraUsageDescription"],
        toml::Value::String("Alias uses the camera to let the character follow your face.".to_string())
    );
    assert_eq!(
        manifest.bundle.macos.info_plist["LSUIElement"],
        toml::Value::Boolean(true)
    );
    assert_eq!(
        manifest.bundle.ios.info_plist["NSCameraUsageDescription"],
        toml::Value::String("Alias uses the camera to follow your face on iPhone.".to_string())
    );
    assert_eq!(
        manifest.bundle.android.permissions,
        vec!["android.permission.CAMERA".to_string()]
    );
    assert_eq!(
        manifest.bundle.android.activity.as_deref(),
        Some("com.example.SongActivity")
    );
    assert_eq!(
        manifest.bundle.android.java_sources,
        vec!["platform/android/SongActivity.java"]
    );
}

#[test]
fn bundle_resource_without_destination_defaults_to_source_file_name() {
    let manifest = parse_test_manifest(
        r#"
[[bundle.resource]]
source = "native/AliasVision/Models/yolo/yolov11n-face.mlmodelc"
"#,
    );

    assert_eq!(
        manifest.bundle.resources[0].destination.as_deref(),
        Some("yolov11n-face.mlmodelc")
    );
    assert!(manifest.bundle.resources[0].platforms.is_empty());
}

#[test]
fn bundle_native_library_without_platforms_uses_all_platform_default() {
    let manifest = parse_test_manifest(
        r#"
[[bundle.native_library]]
source = "native/libAliasVision.dylib"
"#,
    );

    assert!(manifest.bundle.native_libraries[0].platforms.is_empty());
}

#[test]
fn bundle_rejects_absolute_source() {
    let result = ProjectManifest::from_toml(&with_engine_packages(
        r#"
[[bundle.native_library]]
source = "/tmp/libAliasVision.dylib"
"#,
    ));

    assert!(matches!(
        result,
        Err(ManifestError::InvalidBundlePath { field, .. })
            if field == "bundle.native_library[0].source"
    ));
}

#[test]
fn bundle_rejects_parent_escape() {
    let result = ProjectManifest::from_toml(&with_engine_packages(
        r#"
[[bundle.resource]]
source = "native/../../outside.mlmodelc"
"#,
    ));

    assert!(matches!(
        result,
        Err(ManifestError::InvalidBundlePath { field, .. })
            if field == "bundle.resource[0].source"
    ));
}

#[test]
fn bundle_rejects_absolute_or_escaping_resource_destination() {
    for destination in ["/tmp/model.mlmodelc", "Models/../../outside.mlmodelc"] {
        let result = ProjectManifest::from_toml(&with_engine_packages(&format!(
            r#"
[[bundle.resource]]
source = "native/model.mlmodelc"
destination = "{destination}"
"#
        )));

        assert!(matches!(
            result,
            Err(ManifestError::InvalidBundlePath { field, .. })
                if field == "bundle.resource[0].destination"
        ));
    }
}

#[test]
fn bundle_rejects_explicitly_empty_resource_destination() {
    let result = ProjectManifest::from_toml(&with_engine_packages(
        r#"
[[bundle.resource]]
source = "native/model.mlmodelc"
destination = ""
"#,
    ));

    assert!(matches!(
        result,
        Err(ManifestError::InvalidBundlePath { field, .. })
            if field == "bundle.resource[0].destination"
    ));
}

#[test]
fn manifest_without_bundle_declarations_keeps_existing_defaults() {
    let manifest = ProjectManifest::from_toml_named(
        &with_engine_packages(
            r#"
[native_plugins]
probe = { path = "plugins/probe", importers = false }
"#,
        ),
        "existing-project",
    )
    .unwrap();

    assert_eq!(manifest.project.name, "existing-project");
    assert_eq!(manifest.native_plugins.len(), 1);
    assert!(manifest.bundle.native_libraries.is_empty());
    assert!(manifest.bundle.resources.is_empty());
    assert!(manifest.bundle.macos.entitlements.is_none());
    assert!(manifest.bundle.macos.info_plist.is_empty());
    assert!(manifest.bundle.ios.info_plist.is_empty());
}
