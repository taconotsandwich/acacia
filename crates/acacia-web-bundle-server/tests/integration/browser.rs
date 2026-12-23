use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    process::ExitStatus,
    thread,
    time::{Duration, Instant},
};

use acacia_process_supervisor::{process_is_running, write_executable};
use acacia_web_bundle_server::{HeadlessBrowser, HeadlessBrowserError};
use tempfile::TempDir;

/// Ends a test whose browser never does what it waits for.
const LIMIT: Duration = Duration::from_secs(60);

/// Starts a helper, writes the process ids of both and runs until it is ended.
const RUNS: &str = "sleep 600 & echo \"$$ $!\" > processes.new && mv processes.new processes\nwait\n";

/// A script that stands in for Chrome. In the folder it is in, it writes its
/// arguments, one to a line, and what its profile holds, and then runs a body.
struct Browser {
    folder: TempDir,
}

impl Browser {
    fn new(body: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let script = format!(
            "#!/bin/sh\nprofile=$(printf '%s\\n' \"$@\" | sed -n 's/^--user-data-dir=//p')\n\
             cd \"$(dirname \"$0\")\"\nprintf '%s\\n' \"$@\" > arguments\nls -A \"$profile\" > profile\n{body}"
        );
        write_executable(&folder.path().join("chrome"), Cursor::new(script)).unwrap();
        Self { folder }
    }

    fn executable(&self) -> PathBuf {
        self.folder.path().join("chrome")
    }

    fn open(&self, url: &str) -> HeadlessBrowser {
        HeadlessBrowser::open(&self.executable(), url).unwrap()
    }

    /// The text of a file the script writes, once it is there.
    fn read(&self, name: &str) -> String {
        let path = self.folder.path().join(name);
        wait_for(|| fs::read_to_string(&path).ok().filter(|text| !text.is_empty()))
    }

    /// The process ids of the script and of its helper.
    fn processes(&self) -> Vec<u32> {
        let processes = self.read("processes");
        processes.split_whitespace().map(|id| id.parse().unwrap()).collect()
    }

    /// The profile folder the script was given, once it wrote what it holds.
    fn profile(&self) -> PathBuf {
        self.processes();
        let arguments = self.read("arguments");
        let mut profiles = arguments
            .lines()
            .filter_map(|line| line.strip_prefix("--user-data-dir="));
        let profile = PathBuf::from(profiles.next().unwrap());
        assert_eq!(profiles.next(), None);
        profile
    }
}

fn wait_for<T>(mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "the browser never did what the test waits for"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn ended(browser: &mut HeadlessBrowser) -> ExitStatus {
    wait_for(|| browser.exit_status().unwrap())
}

fn assert_gone(processes: &[u32]) {
    assert_eq!(processes.len(), 2);
    for process in processes {
        assert!(!process_is_running(*process).unwrap(), "process {process} was left");
    }
}

fn is_empty_folder(path: &Path) -> bool {
    fs::read_dir(path).unwrap().next().is_none()
}

#[test]
fn the_browser_opens_the_page_without_a_window_in_an_empty_profile() {
    let chrome = Browser::new(RUNS);
    let url = "http://127.0.0.1:1/?key=a%20b&other=%22";
    let mut browser = chrome.open(url);

    let profile = chrome.profile();
    let arguments = chrome.read("arguments");
    let arguments: Vec<&str> = arguments.lines().collect();
    assert_eq!(arguments.first(), Some(&"--headless=new"));
    assert_eq!(arguments.last(), Some(&url));
    assert_eq!(fs::read_to_string(chrome.folder.path().join("profile")).unwrap(), "");
    assert!(is_empty_folder(&profile));
    browser.close().unwrap();
}

#[test]
fn each_browser_has_a_profile_of_its_own_that_goes_with_it() {
    let [first, second] = [(); 2].map(|()| Browser::new(RUNS));
    let [first_browser, second_browser] = [&first, &second].map(|chrome| chrome.open("http://127.0.0.1:1/"));
    let [first, second] = [first.profile(), second.profile()];
    assert_ne!(first, second);
    drop(first_browser);
    assert!(!first.exists());
    assert!(second.is_dir());
    drop(second_browser);
    assert!(!second.exists());
}

#[test]
fn closing_leaves_no_process_and_can_be_repeated() {
    let chrome = Browser::new(RUNS);
    let mut browser = chrome.open("http://127.0.0.1:1/");
    let processes = chrome.processes();
    assert_eq!(browser.exit_status().unwrap(), None);
    browser.close().unwrap();
    assert_gone(&processes);
    let status = browser.exit_status().unwrap();
    assert!(status.is_some_and(|status| !status.success()), "{status:?}");
    browser.close().unwrap();
}

#[test]
fn dropping_a_browser_leaves_no_process() {
    let chrome = Browser::new(RUNS);
    let browser = chrome.open("http://127.0.0.1:1/");
    let processes = chrome.processes();
    drop(browser);
    assert_gone(&processes);
}

#[test]
fn a_browser_that_ends_by_itself_tells_how_and_takes_its_helpers_with_it() {
    let chrome = Browser::new("sleep 600 & echo \"$$ $!\" > processes\nexit 3\n");
    let mut browser = chrome.open("http://127.0.0.1:1/");
    let status = ended(&mut browser);
    assert_eq!(status.code(), Some(3));
    assert_eq!(browser.exit_status().unwrap(), Some(status));
    browser.close().unwrap();
    assert_gone(&chrome.processes());
    assert_eq!(browser.exit_status().unwrap(), Some(status));
}

#[test]
fn a_browser_that_cannot_start_is_refused_without_the_address_of_its_page() {
    let folder = tempfile::tempdir().unwrap();
    let error = HeadlessBrowser::open(&folder.path().join("chrome"), "http://127.0.0.1:1/?key=secret")
        .err()
        .unwrap();
    assert!(matches!(error, HeadlessBrowserError::Spawn(_)), "{error:?}");
    for text in [error.to_string(), format!("{error:?}")] {
        assert!(!text.contains("secret") && !text.contains("127.0.0.1"), "{text}");
    }
}
