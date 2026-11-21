use crate::{CREDENTIAL_ISOLATION_ARGS, HARDWARE_WEBGPU_ARGS, Launch};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Chrome(pub Child);
impl Chrome {
    pub fn start(chrome: &Path, profile: &Path, launch: &Launch<'_>) -> Self {
        Self(
            config(chrome, profile, launch)
                .spawn()
                .unwrap_or_else(|error| panic!("launching {}: {error}", chrome.display())),
        )
    }

    pub fn endpoint(&mut self, profile: &Path, timeout: Duration) -> Result<(u16, String), String> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(contents) = fs::read_to_string(profile.join("DevToolsActivePort")) {
                let mut lines = contents.lines();
                if let (Some(port), Some(path)) = (
                    lines.next().and_then(|line| line.parse().ok()),
                    lines.next(),
                ) {
                    return Ok((port, path.to_owned()));
                }
            }
            if let Some(status) = self.0.try_wait().map_err(|error| error.to_string())? {
                return Err(format!("Chrome exited: {status}"));
            }
            if Instant::now() >= deadline {
                return Err("Chrome did not publish its DevTools endpoint".into());
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn wait(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while matches!(self.0.try_wait(), Ok(None)) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(25));
        }
    }
}
impl Drop for Chrome {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

pub(super) fn config(chrome: &Path, profile: &Path, launch: &Launch<'_>) -> Command {
    let mut command = Command::new(chrome);
    command
        .args([
            "--headless=new",
            "--no-sandbox",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .args(flags(launch))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if launch.ignore_certificate_errors {
        command.arg("--ignore-certificate-errors");
    }
    command.arg("about:blank");
    command
}

fn flags(launch: &Launch<'_>) -> Vec<String> {
    let mut flags: Vec<(String, Vec<String>)> = Vec::new();
    for flag in CREDENTIAL_ISOLATION_ARGS
        .iter()
        .chain(HARDWARE_WEBGPU_ARGS)
        .chain(launch.args)
    {
        let flag = flag
            .strip_prefix("--")
            .unwrap_or_else(|| panic!("browser flag {flag:?} does not start with --"));
        let (name, value) = flag
            .split_once('=')
            .map_or((flag, None), |(name, value)| (name, Some(value)));
        let index = flags
            .iter()
            .position(|(key, _)| key == name)
            .unwrap_or_else(|| {
                flags.push((name.to_owned(), Vec::new()));
                flags.len() - 1
            });
        if let Some(value) = value {
            for value in value.split(',') {
                if !flags[index].1.iter().any(|old| old == value) {
                    flags[index].1.push(value.to_owned());
                }
            }
        }
    }
    flags
        .into_iter()
        .map(|(name, values)| {
            if values.is_empty() {
                format!("--{name}")
            } else {
                format!("--{name}={}", values.join(","))
            }
        })
        .collect()
}
