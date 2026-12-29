use super::*;
use acacia_bench::registry::{BenchmarkRegistry, Capability};

fn registry() -> BenchmarkRegistry {
    crate::test_support::registry(
        r#"
sets=["smoke"]
[[targets]]
id="work"
sets=["smoke"]
runner="command"
source="work.py"
command=["python3","{output}/work.py"]
cases=["work.case"]
metric="count"
"#,
    )
    .unwrap()
}

#[test]
fn unavailable_platforms_skip_all_tools_and_capability_processes() {
    let mut registry = registry();
    registry.capabilities.insert(
        "absent-host".into(),
        Capability {
            platforms: vec!["unsupported-host".into()],
            probe: Some("this-probe-must-never-execute".into()),
            tools: BTreeMap::from([("acacia-no-such-tool".into(), vec!["--version".into()])]),
            ..Default::default()
        },
    );
    registry.targets.get_mut("work").unwrap().capabilities = vec!["absent-host".into()];
    let directory = tempfile::tempdir().unwrap();
    let available = preflight(directory.path(), &registry.select("all").unwrap()).unwrap();
    assert_eq!(available["work"], Some("absent-host".into()));
}

#[test]
fn missing_target_or_capability_tools_make_only_their_targets_unavailable() {
    for capability_tool in [false, true] {
        let mut registry = registry();
        let tools = BTreeMap::from([("acacia-no-such-tool".into(), vec!["--version".into()])]);
        if capability_tool {
            registry.capabilities.insert(
                "tools".into(),
                Capability {
                    tools,
                    ..Default::default()
                },
            );
            registry.targets.get_mut("work").unwrap().capabilities = vec!["tools".into()];
        } else {
            registry.targets.get_mut("work").unwrap().tools = tools;
        }
        let directory = tempfile::tempdir().unwrap();
        let selection = registry.select("all").unwrap();
        let available = preflight(directory.path(), &selection).unwrap();
        assert!(available["work"].as_ref().unwrap().contains("acacia-no-such-tool"));
        assert!(available_selection(&selection, &available).targets.is_empty());
    }
}

#[test]
fn mobile_frame_targets_are_registered_and_unavailable_without_emulator_or_mac() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let registry = BenchmarkRegistry::load(&root).unwrap();

    for (target, capability, expected_cases) in [
        (
            "android-frame",
            "android-emulator-frame",
            [
                "android.frame.2d.empty",
                "android.frame.2d.sprites-1000",
                "android.frame.3d.empty",
                "android.frame.3d.meshes-1000",
            ],
        ),
        (
            "ios-frame",
            "ios-simulator-frame",
            [
                "ios.frame.2d.empty",
                "ios.frame.2d.sprites-1000",
                "ios.frame.3d.empty",
                "ios.frame.3d.meshes-1000",
            ],
        ),
    ] {
        let selection = registry.select(target).unwrap();
        let entry = &selection.targets[0];
        assert_eq!(entry.capabilities, vec![capability.to_owned()]);
        let case_ids: Vec<&str> = entry.cases.iter().map(String::as_str).collect();
        assert_eq!(case_ids, expected_cases);
    }

    let android = registry.select("android-frame").unwrap();
    let missing_serial = preflight_with(&root, &android, "linux", "x86_64", |_| None, |_| Ok(())).unwrap();
    assert_eq!(missing_serial["android-frame"], Some("android-emulator-frame".into()));

    let blank_serial = preflight_with(
        &root,
        &android,
        "linux",
        "x86_64",
        |_| Some(OsString::new()),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(blank_serial["android-frame"], Some("android-emulator-frame".into()));

    let missing_adb = preflight_with(
        &root,
        &android,
        "linux",
        "x86_64",
        |key| (key == "ACACIA_BENCH_ANDROID_SERIAL").then(|| OsString::from("emulator-5554")),
        |tool| Err(format!("{tool} not found")),
    )
    .unwrap();
    assert!(missing_adb["android-frame"].as_ref().unwrap().contains("tool adb"));

    let ready_android = preflight_with(
        &root,
        &android,
        "linux",
        "x86_64",
        |key| (key == "ACACIA_BENCH_ANDROID_SERIAL").then(|| OsString::from("emulator-5554")),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(ready_android["android-frame"], None);

    let ios = registry.select("ios-frame").unwrap();
    let ios_on_linux = preflight_with(
        &root,
        &ios,
        "linux",
        "x86_64",
        |key| (key == "ACACIA_BENCH_IOS_SIMULATOR").then(|| OsString::from("SIM-UDID")),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(ios_on_linux["ios-frame"], Some("ios-simulator-frame".into()));

    let ios_missing_udid = preflight_with(&root, &ios, "macos", "aarch64", |_| None, |_| Ok(())).unwrap();
    assert_eq!(ios_missing_udid["ios-frame"], Some("ios-simulator-frame".into()));

    let ios_blank_udid =
        preflight_with(&root, &ios, "macos", "aarch64", |_| Some(OsString::new()), |_| Ok(())).unwrap();
    assert_eq!(ios_blank_udid["ios-frame"], Some("ios-simulator-frame".into()));

    let ios_missing_xcode = preflight_with(
        &root,
        &ios,
        "macos",
        "aarch64",
        |key| (key == "ACACIA_BENCH_IOS_SIMULATOR").then(|| OsString::from("SIM-UDID")),
        |tool| Err(format!("{tool} missing")),
    )
    .unwrap();
    let reason = ios_missing_xcode["ios-frame"].as_ref().unwrap();
    assert!(reason.contains("xcodebuild") || reason.contains("xcrun"), "{reason}");

    let ready_ios = preflight_with(
        &root,
        &ios,
        "macos",
        "aarch64",
        |key| (key == "ACACIA_BENCH_IOS_SIMULATOR").then(|| OsString::from("SIM-UDID")),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(ready_ios["ios-frame"], None);
}
