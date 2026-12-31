//! A browser without a window for a page of a bundle.

use std::{
    io,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use acacia_chrome_for_testing::{CREDENTIAL_ISOLATION_ARGS, HARDWARE_WEBGPU_ARGS, Missing, chrome_for_testing};
use acacia_process_supervisor::{ProcessContainment, ProcessSpawnError, child_has_exited};
use tempfile::TempDir;

/// How long the processes of a browser are waited for once they were ended.
const CLOSE_LIMIT: Duration = Duration::from_secs(2);
const CLOSE_POLL: Duration = Duration::from_millis(5);

/// Why a [`HeadlessBrowser`] did not start, or did not end in order.
#[derive(Debug, thiserror::Error)]
pub enum HeadlessBrowserError {
    /// This computer has no browser to start.
    #[error(transparent)]
    Missing(#[from] Missing),

    #[error("failed to create the profile of the headless browser: {source}")]
    Profile {
        #[source]
        source: io::Error,
    },

    #[error(transparent)]
    Spawn(#[from] ProcessSpawnError),

    /// What went wrong while the browser was ended, one text for each failure.
    #[error("{}", .failures.join("; "))]
    Close { failures: Vec<String> },
}

/// Chrome for Testing without a window, with one page open in it.
///
/// It is a browser of its own: its profile is empty when it starts and goes
/// with it, so no two of them share what a page saves. None of its processes
/// outlives it: [`close`](Self::close) or a drop ends them all.
pub struct HeadlessBrowser {
    process: Child,
    containment: ProcessContainment,
    /// How the browser ended, once its process is reaped.
    ended: Option<ExitStatus>,
    closed: bool,
    _profile: TempDir,
}

impl HeadlessBrowser {
    /// The browser of this computer: the pinned Chrome for Testing that the
    /// environment names.
    pub fn locate() -> Result<PathBuf, HeadlessBrowserError> {
        Ok(chrome_for_testing()?)
    }

    /// Starts `executable`, which [`locate`](Self::locate) gives, on the page
    /// at `url`. No error names `url`: its query can hold a secret.
    pub fn open(executable: &Path, url: &str) -> Result<Self, HeadlessBrowserError> {
        let profile = tempfile::tempdir().map_err(|source| HeadlessBrowserError::Profile { source })?;
        let mut command = Command::new(executable);
        command
            .args(arguments(profile.path(), url))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (process, containment) = ProcessContainment::spawn(&mut command)?;
        Ok(Self {
            process,
            containment,
            ended: None,
            closed: false,
            _profile: profile,
        })
    }

    /// How the browser ended, or `None` while it runs. Whatever a browser that
    /// ended by itself left running is ended here.
    pub fn exit_status(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.ended.is_none() && child_has_exited(&mut self.process)? {
            // Until the browser is reaped, its id names no group but its own.
            self.containment.terminate()?;
            self.ended = Some(self.process.wait()?);
        }
        Ok(self.ended)
    }

    /// Ends the browser and returns once none of its processes is left.
    /// Closing again does nothing.
    pub fn close(&mut self) -> Result<(), HeadlessBrowserError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut failures = Vec::new();
        let deadline = Instant::now() + CLOSE_LIMIT;
        if self.ended.is_none() {
            if let Err(error) = self.containment.terminate() {
                failures.push(error.to_string());
            }
            failures.extend(wait_until(deadline, "browser did not exit after termination", || {
                self.ended = self.process.try_wait()?;
                Ok(self.ended.is_some())
            }));
        }
        // The kill reaches every process in the containment at once, but only
        // the browser is reaped here: its helpers pass to the init process,
        // which reaps them in its own time. One that has ended and waits for
        // that counts as gone; only one that still runs is waited for.
        failures.extend(wait_until(
            deadline,
            "browser process containment remained populated",
            || self.containment.is_empty(),
        ));
        if failures.is_empty() {
            Ok(())
        } else {
            Err(HeadlessBrowserError::Close { failures })
        }
    }
}

impl Drop for HeadlessBrowser {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// The browser's command line: headless, kept off the host's keychain and
/// password store, with WebGPU on the host's GPU and `profile` as its
/// profile, opening `url`.
fn arguments(profile: &Path, url: &str) -> Vec<String> {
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
    arguments.push(url.to_owned());
    arguments
}

/// Waits until `gone` holds. Gives what went wrong otherwise: the error of
/// `gone`, or `late` once `deadline` has passed.
fn wait_until(deadline: Instant, late: &str, mut gone: impl FnMut() -> io::Result<bool>) -> Option<String> {
    loop {
        match gone() {
            Ok(true) => return None,
            Ok(false) if Instant::now() < deadline => thread::sleep(CLOSE_POLL),
            Ok(false) => return Some(late.to_owned()),
            Err(error) => return Some(error.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "tests/browser.rs"]
mod tests;
