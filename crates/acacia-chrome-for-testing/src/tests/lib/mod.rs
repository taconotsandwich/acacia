use super::*;

// The tests hold the browser to this version rather than the committed pin, so
// none of them reads .config/dev-tools.toml; the probe and the browser tests
// run against the committed pin.
const PINNED: &str = "1.2.3.4";

#[test]
fn a_pin_is_the_quoted_value_of_its_own_key() {
    let pins = "# Tool pins\n\
                chrome-for-testing-linux64-sha256 = \"0123abcd\"\n\
                chrome-for-testing = \"1.2.3.4\"\n\
                just = 1.0\n";
    assert_eq!(pin(pins, "chrome-for-testing"), Some(PINNED));
    assert_eq!(
        pin(pins, "chrome-for-testing-linux64-sha256"),
        Some("0123abcd")
    );
    assert_eq!(pin(pins, "chrome"), None);
    assert_eq!(pin(pins, "just"), None);
}

#[test]
fn an_unset_variable_is_not_configured() {
    let missing = locate_version(None, PINNED).unwrap_err();
    assert_eq!(missing, Missing::NotConfigured);
    let message = missing.to_string();
    assert!(message.contains(PATH_ENV), "{message}");
    assert!(message.contains("install Chrome for Testing"), "{message}");
}

#[test]
fn an_empty_variable_is_misconfigured() {
    let missing = locate_version(Some(OsString::new()), PINNED).unwrap_err();
    assert_eq!(
        missing,
        Missing::Misconfigured("the value is empty".to_owned())
    );
    let message = missing.to_string();
    assert!(message.contains(PATH_ENV), "{message}");
}

#[test]
fn a_nonexistent_path_is_misconfigured_and_named() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("no-such-browser");
    let missing = locate_version(Some(path.clone().into_os_string()), PINNED).unwrap_err();
    let Missing::Misconfigured(reason) = &missing else {
        panic!("{missing:?}");
    };
    assert!(reason.contains(&path.display().to_string()), "{reason}");
}

// One test writes and spawns every fake browser, so no other test in this
// binary forks while a file it just wrote is still open for writing.
#[cfg(unix)]
#[test]
fn only_the_pinned_version_is_located() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let directory = tempfile::tempdir().unwrap();
    let browser = |name: &str, script: &str| {
        let path = directory.path().join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let wrong = browser("wrong", "echo 'Google Chrome for Testing 1.0.0.0'");
    let failing = browser("failing", "echo 'no display' >&2; exit 3");
    let pinned = browser(
        "pinned",
        &format!("echo 'Google Chrome for Testing {PINNED} '"),
    );

    let Err(Missing::Misconfigured(reason)) =
        locate_version(Some(wrong.clone().into_os_string()), PINNED)
    else {
        panic!("a wrong version must be misconfigured");
    };
    assert!(reason.contains(&wrong.display().to_string()), "{reason}");
    assert!(
        reason.contains("Google Chrome for Testing 1.0.0.0"),
        "{reason}"
    );

    let Err(Missing::Misconfigured(reason)) =
        locate_version(Some(failing.into_os_string()), PINNED)
    else {
        panic!("a nonzero exit must be misconfigured");
    };
    assert!(reason.contains("no display"), "{reason}");

    assert_eq!(
        locate_version(Some(pinned.clone().into_os_string()), PINNED),
        Ok(pinned)
    );
}
