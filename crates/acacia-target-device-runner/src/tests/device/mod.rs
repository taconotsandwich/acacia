use super::*;

#[test]
fn resolve_device_id_prefers_explicit_then_env_then_discovery() {
    let explicit = resolve_device_id(
        Some("explicit-serial"),
        "ACACIA_TEST_ENV",
        |_| Some(OsString::from("env-serial")),
        || Ok("discovered".to_owned()),
    )
    .unwrap();
    assert_eq!(explicit, "explicit-serial");

    let from_env = resolve_device_id(
        None,
        "ACACIA_TEST_ENV",
        |_| Some(OsString::from("emulator-5554")),
        || Ok("discovered".to_owned()),
    )
    .unwrap();
    assert_eq!(from_env, "emulator-5554");

    let empty_env = resolve_device_id(
        None,
        "ACACIA_TEST_ENV",
        |_| Some(OsString::from("  ")),
        || Ok("discovered".to_owned()),
    )
    .unwrap_err();
    assert!(matches!(empty_env, RunnerError::DeviceRun(msg) if msg.contains("non-empty")));

    let discovered = resolve_device_id(None, "ACACIA_TEST_ENV", |_| None, || Ok("discovered".to_owned())).unwrap();
    assert_eq!(discovered, "discovered");
}

#[test]
fn adb_device_discovery_accepts_one_online_device_and_rejects_ambiguous_sets() {
    let one = "List of devices attached\n* daemon started successfully\nemulator-5554\tdevice\n";
    assert_eq!(parse_single_adb_device(one).unwrap(), "emulator-5554");

    let ignores_offline = "List of devices attached\nemulator-5554\toffline\nemulator-5556\tdevice\n";
    assert_eq!(parse_single_adb_device(ignores_offline).unwrap(), "emulator-5556");

    assert!(parse_single_adb_device("List of devices attached\nemulator-5554\tunauthorized\n").is_err());
    assert!(
        parse_single_adb_device("List of devices attached\nemulator-5554\tdevice\nemulator-5556\tdevice\n").is_err()
    );
}

#[test]
fn simulator_json_queries_state_and_single_booted_device() {
    let json = r#"{
        "devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-18-0": [
                {"udid": "UDID-1", "state": "Shutdown", "isAvailable": true},
                {"udid": "UDID-2", "state": "Booted", "isAvailable": true},
                {"udid": "UDID-3", "state": "Booted", "isAvailable": false}
            ]
        }
    }"#;
    assert_eq!(simulator_state(json, "UDID-1").unwrap().as_deref(), Some("Shutdown"));
    assert_eq!(simulator_state(json, "UDID-2").unwrap().as_deref(), Some("Booted"));
    assert!(simulator_state(json, "UDID-3").is_err());
    assert_eq!(simulator_state(json, "MISSING").unwrap(), None);
    assert_eq!(parse_single_booted_simulator(json).unwrap(), "UDID-2");
}
