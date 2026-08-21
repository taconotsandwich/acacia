use super::*;

#[test]
fn smoke_duration_rejects_zero_seconds() {
    assert_eq!(smoke_duration(None).unwrap(), None);
    assert_eq!(
        smoke_duration(Some(3)).unwrap(),
        Some(Duration::from_secs(3))
    );
    assert!(smoke_duration(Some(0)).is_err());
}

#[test]
fn server_run_accepts_only_host_compatible_desktop_targets() {
    let host = TargetPlatform::detect_host();
    assert_eq!(server_target_runs_on_host(host), host.is_native_host());
    assert!(!server_target_runs_on_host(TargetPlatform::Android));
    assert!(!server_target_runs_on_host(TargetPlatform::Ios));
    assert!(!server_target_runs_on_host(TargetPlatform::Web));
}

#[test]
fn simctl_device_parser_reads_booted_and_shutdown_devices() {
    let devices = parse_simctl_devices(
        r#"
== Devices ==
-- iOS 19.0 --
    iPhone 16 Pro (11111111-2222-3333-4444-555555555555) (Booted)
    iPad Air 13-inch (66666666-7777-8888-9999-AAAAAAAAAAAA) (Shutdown)
"#,
    );

    assert_eq!(
        devices,
        vec![
            SimctlDevice {
                name: "iPhone 16 Pro".to_string(),
                udid: "11111111-2222-3333-4444-555555555555".to_string(),
                state: "Booted".to_string(),
            },
            SimctlDevice {
                name: "iPad Air 13-inch".to_string(),
                udid: "66666666-7777-8888-9999-AAAAAAAAAAAA".to_string(),
                state: "Shutdown".to_string(),
            },
        ]
    );
}
