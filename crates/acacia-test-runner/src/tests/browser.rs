use super::*;
use acacia_chrome_for_testing::Missing;

#[test]
fn the_browser_launches_off_the_keychain() {
    let arguments = arguments(Path::new("profile"), "http://127.0.0.1:1/".into());
    for flag in CREDENTIAL_ISOLATION_ARGS {
        assert!(
            arguments.iter().any(|argument| argument == flag),
            "{flag} is missing from {arguments:?}"
        );
    }
}

#[test]
fn an_unset_browser_path_is_reported_by_name() {
    let message = browser_executable(None).unwrap_err();
    assert_eq!(message, Missing::NotConfigured.to_string());
    assert!(message.starts_with(PATH_ENV), "{message}");
}
