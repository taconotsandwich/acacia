use std::fs;

use super::*;

#[test]
fn parses_android_arguments_with_defaults_and_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let apk = dir.path().join("app-debug.apk");
    fs::write(&apk, b"apk").unwrap();
    let log_out = dir.path().join("logs/android.log");

    let parsed = parse_args(vec![
        OsString::from("android"),
        OsString::from("--apk"),
        apk.as_os_str().to_os_string(),
        OsString::from("--package"),
        OsString::from("com.acacia.sample_2d_minimal"),
    ])
    .unwrap();
    assert_eq!(
        parsed,
        Command::Android(AndroidOptions {
            apk: apk.clone(),
            package: "com.acacia.sample_2d_minimal".to_owned(),
            activity: DEFAULT_ANDROID_ACTIVITY.to_owned(),
            device: None,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
            log_out: None,
            expect_logs: Vec::new(),
        })
    );

    let customized = parse_args(vec![
        OsString::from("android"),
        OsString::from("--apk"),
        apk.as_os_str().to_os_string(),
        OsString::from("--package"),
        OsString::from("com.acacia.sample_2d_minimal"),
        OsString::from("--activity"),
        OsString::from("com.acacia.CustomActivity"),
        OsString::from("--device"),
        OsString::from("emulator-5554"),
        OsString::from("--timeout-secs"),
        OsString::from("45"),
        OsString::from("--log-out"),
        log_out.as_os_str().to_os_string(),
        OsString::from("--expect-log"),
        OsString::from("starting Acacia project"),
        OsString::from("--expect-log"),
        OsString::from("graphics backend:"),
    ])
    .unwrap();
    assert_eq!(
        customized,
        Command::Android(AndroidOptions {
            apk,
            package: "com.acacia.sample_2d_minimal".to_owned(),
            activity: "com.acacia.CustomActivity".to_owned(),
            device: Some("emulator-5554".to_owned()),
            timeout: Duration::from_secs(45),
            log_out: Some(log_out),
            expect_logs: vec!["starting Acacia project".to_owned(), "graphics backend:".to_owned(),],
        })
    );
}

#[test]
fn parses_ios_sim_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("Sample.app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("Info.plist"), b"plist").unwrap();

    let parsed = parse_args(vec![
        OsString::from("ios-sim"),
        OsString::from("--app"),
        app.as_os_str().to_os_string(),
        OsString::from("--bundle-id"),
        OsString::from("com.acacia.sample-2d-minimal"),
        OsString::from("--app-name"),
        OsString::from("sample-2d-minimal"),
        OsString::from("--device"),
        OsString::from("11111111-2222-3333-4444-555555555555"),
        OsString::from("--timeout-secs"),
        OsString::from("90"),
    ])
    .unwrap();
    assert_eq!(
        parsed,
        Command::IosSim(IosSimOptions {
            app,
            bundle_id: "com.acacia.sample-2d-minimal".to_owned(),
            app_name: "sample-2d-minimal".to_owned(),
            device: Some("11111111-2222-3333-4444-555555555555".to_owned()),
            timeout: Duration::from_secs(90),
            log_out: None,
            expect_logs: Vec::new(),
        })
    );
}

#[test]
fn rejects_invalid_arguments_and_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let apk = dir.path().join("app.apk");
    fs::write(&apk, b"apk").unwrap();
    let empty_app = dir.path().join("Empty.app");
    fs::create_dir(&empty_app).unwrap();

    assert!(parse_args(Vec::new()).is_err());
    assert!(parse_args(vec![OsString::from("windows")]).is_err());
    assert!(
        parse_args(vec![
            OsString::from("android"),
            OsString::from("--apk"),
            dir.path().join("missing.apk").into_os_string(),
            OsString::from("--package"),
            OsString::from("com.acacia.app"),
        ])
        .is_err()
    );
    assert!(
        parse_args(vec![
            OsString::from("android"),
            OsString::from("--apk"),
            apk.as_os_str().to_os_string(),
            OsString::from("--package"),
            OsString::from("not_a_domain"),
        ])
        .is_err()
    );
    assert!(
        parse_args(vec![
            OsString::from("android"),
            OsString::from("--apk"),
            apk.as_os_str().to_os_string(),
            OsString::from("--package"),
            OsString::from("com.acacia.app"),
            OsString::from("--timeout-secs"),
            OsString::from("0"),
        ])
        .is_err()
    );
    assert!(
        parse_args(vec![
            OsString::from("android"),
            OsString::from("--apk"),
            apk.as_os_str().to_os_string(),
            OsString::from("--package"),
            OsString::from("com.acacia.app"),
            OsString::from("--expect-log"),
            OsString::from(""),
        ])
        .is_err()
    );
    assert!(
        parse_args(vec![
            OsString::from("ios-sim"),
            OsString::from("--app"),
            empty_app.into_os_string(),
            OsString::from("--bundle-id"),
            OsString::from("com.acacia.app"),
            OsString::from("--app-name"),
            OsString::from("app"),
        ])
        .is_err()
    );
}
