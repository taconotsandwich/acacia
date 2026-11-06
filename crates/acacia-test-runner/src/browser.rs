use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_chrome_for_testing::{CREDENTIAL_ISOLATION_ARGS, HARDWARE_WEBGPU_ARGS, PATH_ENV};
use acacia_process_supervisor::ProcessContainment;
use acacia_test::TestLog;

mod server;
use server::BrowserServer;

pub(crate) struct BrowserLease {
    child: Child,
    containment: ProcessContainment,
    server: BrowserServer,
    _profile: tempfile::TempDir,
    closed: bool,
}

impl BrowserLease {
    pub(crate) fn launch(
        root: &Path,
        canceled: &AtomicBool,
        deadline: Instant,
    ) -> Result<(Self, std::net::TcpStream), String> {
        if canceled.load(Ordering::Acquire) {
            return Err("browser startup canceled".into());
        }
        if Instant::now() >= deadline {
            return Err("browser startup deadline expired".into());
        }
        let executable = browser_executable(std::env::var_os(PATH_ENV))?;
        let profile = tempfile::tempdir().map_err(error)?;
        let (server, stream, url) = BrowserServer::start(root)?;
        let mut command = Command::new(executable);
        command
            .args(arguments(profile.path(), url))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (child, containment) = ProcessContainment::spawn(&mut command).map_err(error)?;
        Ok((
            Self {
                child,
                containment,
                server,
                _profile: profile,
                closed: false,
            },
            stream,
        ))
    }

    /// What the page has written to its console since the last call.
    pub(crate) fn take_console(&self) -> Vec<TestLog> {
        self.server.take_console()
    }

    pub(crate) fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut failures = Vec::new();
        if let Err(error) = self.containment.terminate() {
            failures.push(error.to_string());
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Ok(None) => {
                    failures.push("browser did not exit after termination".into());
                    break;
                }
                Err(error) => {
                    failures.push(error.to_string());
                    break;
                }
            }
        }
        if let Err(error) = self.server.close() {
            failures.push(error);
        }
        // The kill reaches every process in the containment at once, but only
        // the browser is reaped here: its helpers pass to the init process,
        // which reaps them in its own time, so one can outlast the browser.
        loop {
            match self.containment.is_empty() {
                Ok(true) => break,
                Ok(false) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Ok(false) => {
                    failures.push("browser process containment remained populated".into());
                    break;
                }
                Err(error) => {
                    failures.push(error.to_string());
                    break;
                }
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}
impl Drop for BrowserLease {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// The pinned Chrome for Testing that `path`, a value of [`PATH_ENV`], names.
fn browser_executable(path: Option<OsString>) -> Result<PathBuf, String> {
    acacia_chrome_for_testing::locate(path).map_err(|missing| missing.to_string())
}

/// The browser's command line: headless, kept off the host's keychain and
/// password store, with WebGPU on the host's GPU and `profile` as its
/// profile, opening `url`.
fn arguments(profile: &Path, url: String) -> Vec<String> {
    let mut arguments = [
        "--headless=new",
        // The page is the project's own build, served from loopback; Chrome
        // refuses to start as root, or without user namespaces, sandboxed.
        "--no-sandbox",
        "--no-first-run",
        "--no-default-browser-check",
        "--enable-unsafe-webgpu",
    ]
    .iter()
    .chain(CREDENTIAL_ISOLATION_ARGS)
    .chain(HARDWARE_WEBGPU_ARGS)
    .map(|flag| (*flag).to_owned())
    .collect::<Vec<_>>();
    arguments.push(format!("--user-data-dir={}", profile.display()));
    arguments.push(url);
    arguments
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
#[path = "tests/browser.rs"]
mod tests;
