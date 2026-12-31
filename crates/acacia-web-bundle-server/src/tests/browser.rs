use acacia_chrome_for_testing::PATH_ENV;

use super::*;

#[test]
fn the_browser_launches_off_the_keychain() {
    let arguments = arguments(Path::new("profile"), "http://127.0.0.1:1/");
    for flag in CREDENTIAL_ISOLATION_ARGS {
        assert!(
            arguments.iter().any(|argument| argument == flag),
            "{flag} is missing from {arguments:?}"
        );
    }
}

#[test]
fn the_browser_launches_webgpu_on_the_host_gpu() {
    let arguments = arguments(Path::new("profile"), "http://127.0.0.1:1/");
    for flag in HARDWARE_WEBGPU_ARGS {
        assert!(
            arguments.iter().any(|argument| argument == flag),
            "{flag} is missing from {arguments:?}"
        );
    }
}

#[test]
fn an_unset_browser_path_is_reported_by_name() {
    let message = HeadlessBrowserError::from(Missing::NotConfigured).to_string();
    assert_eq!(message, Missing::NotConfigured.to_string());
    assert!(message.starts_with(PATH_ENV), "{message}");
}

#[test]
fn the_browser_is_the_one_the_environment_names() {
    let named = chrome_for_testing().map_err(|missing| missing.to_string());
    let located = HeadlessBrowser::locate().map_err(|error| error.to_string());
    assert_eq!(located, named);
}

#[test]
fn a_wait_ends_with_what_it_waits_for_an_error_or_its_deadline() {
    let mut looks = 0;
    let ended = wait_until(Instant::now() + CLOSE_LIMIT, "late", || {
        looks += 1;
        Ok(looks == 3)
    });
    assert_eq!((ended, looks), (None, 3));

    let failed = wait_until(Instant::now() + CLOSE_LIMIT, "late", || Err(io::Error::other("gone")));
    assert_eq!(failed.as_deref(), Some("gone"));

    // Looks once even when the deadline has passed.
    assert_eq!(wait_until(Instant::now(), "late", || Ok(true)), None);
    assert_eq!(
        wait_until(Instant::now(), "late", || Ok(false)).as_deref(),
        Some("late")
    );
}

#[test]
fn every_failure_of_an_end_is_told() {
    let error = HeadlessBrowserError::Close {
        failures: vec!["one".to_owned(), "two".to_owned()],
    };
    assert_eq!(error.to_string(), "one; two");
}

/// A browser in place of Chrome: `process` in `containment`, with `ended` as
/// how it ended if it did so by itself.
#[cfg(unix)]
fn browser(process: Child, containment: ProcessContainment, ended: Option<ExitStatus>) -> HeadlessBrowser {
    HeadlessBrowser {
        process,
        containment,
        ended,
        closed: false,
        _profile: tempfile::tempdir().unwrap(),
    }
}

/// The kill reaches a helper whose parent has yet to collect its exit. It runs
/// nothing and holds nothing, so the close neither waits for that parent nor
/// fails for it.
#[cfg(unix)]
#[test]
fn a_helper_that_waits_to_be_reaped_does_not_hold_the_close() {
    use std::os::unix::process::{CommandExt, ExitStatusExt};

    let (process, containment) = ProcessContainment::spawn(Command::new("sleep").arg("30")).unwrap();
    let mut helper = Command::new("sleep")
        .arg("30")
        .process_group(i32::try_from(process.id()).unwrap())
        .spawn()
        .unwrap();
    let mut browser = browser(process, containment, None);
    browser.close().unwrap();
    // Its parent is this test, which collects it only here.
    assert_eq!(helper.wait().unwrap().signal(), Some(9));
}

/// The kill of a close ends every process of the group at once, so none that
/// it reached still runs afterwards. The one that stays here is a helper of a
/// browser that ended by itself, which nothing has ended.
#[cfg(unix)]
#[test]
fn a_process_that_stays_fails_the_close_and_only_the_first_one() {
    let (mut process, containment) = ProcessContainment::spawn(Command::new("sh").args(["-c", "sleep 30 &"])).unwrap();
    let ended = process.wait().unwrap();
    let mut browser = browser(process, containment, Some(ended));
    let error = browser.close().unwrap_err();
    assert_eq!(error.to_string(), "browser process containment remained populated");
    browser.close().unwrap();
    browser.containment.terminate().unwrap();
}
