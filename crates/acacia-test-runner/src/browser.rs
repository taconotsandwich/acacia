use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_process_supervisor::ProcessContainment;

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
        let executable = browser_executable()?;
        let profile = tempfile::tempdir().map_err(error)?;
        let (server, stream, url) = BrowserServer::start(root)?;
        let mut command = Command::new(executable);
        command
            .args([
                "--headless=new",
                "--no-first-run",
                "--no-default-browser-check",
                "--enable-unsafe-webgpu",
            ])
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg(url)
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
        match self.containment.is_empty() {
            Ok(true) => {}
            Ok(false) => failures.push("browser process containment remained populated".into()),
            Err(error) => failures.push(error.to_string()),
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

fn browser_executable() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("ACACIA_TEST_BROWSER") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
        return Err("ACACIA_TEST_BROWSER must name a Chrome or Chromium executable".into());
    }
    for path in [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ] {
        if Path::new(path).is_file() {
            return Ok(path.into());
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&paths) {
            for name in [
                "chromium",
                "chromium-browser",
                "google-chrome",
                "chrome.exe",
            ] {
                let path = directory.join(name);
                if path.is_file() {
                    return Ok(path);
                }
            }
        }
    }
    Err("browser test target requires Chrome or Chromium; set ACACIA_TEST_BROWSER to its executable".into())
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}
