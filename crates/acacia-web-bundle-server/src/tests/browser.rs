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

/// A browser in place of Chrome, and a process of its group that is gone only
/// after `reaped_after`, as one the container's init has yet to reap.
#[cfg(unix)]
fn browser_with_a_late_helper(reaped_after: Duration) -> (HeadlessBrowser, thread::JoinHandle<()>) {
    use std::os::unix::process::CommandExt;

    let (process, containment) = ProcessContainment::spawn(Command::new("sleep").arg("30")).unwrap();
    // A helper the kill reaches with the browser, whose exit its new parent
    // collects only later, as the container's init does.
    let mut helper = Command::new("sleep")
        .arg("30")
        .process_group(i32::try_from(process.id()).unwrap())
        .spawn()
        .unwrap();
    let reaper = thread::spawn(move || {
        thread::sleep(reaped_after);
        helper.wait().unwrap();
    });
    let browser = HeadlessBrowser {
        process,
        containment,
        ended: None,
        closed: false,
        _profile: tempfile::tempdir().unwrap(),
    };
    (browser, reaper)
}

#[cfg(unix)]
#[test]
fn closing_waits_for_the_containment_to_drain() {
    let (mut browser, reaper) = browser_with_a_late_helper(Duration::from_millis(300));
    let closed = browser.close();
    reaper.join().unwrap();
    closed.unwrap();
}

#[cfg(unix)]
#[test]
fn a_process_that_stays_fails_the_close_and_only_the_first_one() {
    let (mut browser, reaper) = browser_with_a_late_helper(CLOSE_LIMIT + Duration::from_secs(1));
    let error = browser.close().unwrap_err();
    assert_eq!(error.to_string(), "browser process containment remained populated");
    browser.close().unwrap();
    reaper.join().unwrap();
}
