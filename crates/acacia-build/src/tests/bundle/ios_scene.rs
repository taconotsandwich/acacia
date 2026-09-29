use super::*;

mod probe;

#[test]
fn ios_scene_configuration_matches_each_host_on_device_and_simulator() {
    let root = tempfile::tempdir().unwrap();
    let linked = root.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("libacacia_runtime.a"), "runtime").unwrap();
    for target in [TargetPlatform::Ios, TargetPlatform::IosSimulator] {
        for project_tests in [false, true] {
            let out = root.path().join(format!("{target:?}-{project_tests}"));
            let bundle = BundleSection {
                ios: BundleIosSection {
                    info_plist: std::collections::HashMap::from([
                        (
                            "UIApplicationSceneManifest".into(),
                            toml::Value::String("invalid replacement".into()),
                        ),
                        (
                            "NSCameraUsageDescription".into(),
                            toml::Value::String("Camera tracking".into()),
                        ),
                    ]),
                },
                ..Default::default()
            };
            bundle_ios(
                &out,
                "SceneProbe",
                &linked,
                root.path(),
                &bundle,
                target,
                project_tests,
            )
            .unwrap();
            let project = out.join("SceneProbe-ios");
            let plist = plist::Value::from_file(project.join("App/Info.plist")).unwrap();
            let root = plist.as_dictionary().unwrap();
            assert_eq!(
                root["NSCameraUsageDescription"].as_string(),
                Some("Camera tracking")
            );
            let manifest = root["UIApplicationSceneManifest"].as_dictionary().unwrap();
            assert_eq!(
                manifest["UIApplicationSupportsMultipleScenes"].as_boolean(),
                Some(false)
            );
            let configurations = manifest["UISceneConfigurations"].as_dictionary().unwrap();
            assert_eq!(configurations.len(), 1);
            let application = configurations["UIWindowSceneSessionRoleApplication"]
                .as_array()
                .unwrap();
            assert_eq!(application.len(), 1);
            let configuration = application[0].as_dictionary().unwrap();
            assert_eq!(
                configuration["UISceneClassName"].as_string(),
                Some("UIWindowScene")
            );
            assert_eq!(
                configuration["UISceneConfigurationName"].as_string(),
                Some("Acacia")
            );
            let delegate = if project_tests {
                "AcaciaTestSceneDelegate"
            } else {
                "AcaciaSceneDelegate"
            };
            assert_eq!(
                configuration["UISceneDelegateClassName"].as_string(),
                Some(delegate)
            );
            if project_tests {
                let main = std::fs::read_to_string(project.join("Sources/main.m")).unwrap();
                assert!(main.contains("@implementation AcaciaTestSceneDelegate"));
            }
        }
    }
}
