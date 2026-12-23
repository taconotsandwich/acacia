//! Opening a page of a Web bundle in the user's default browser.

use std::process::{Child, Command, Stdio};

use crate::error::RunError;

/// The program that was started to open a page. On Linux it can stay for as
/// long as the browser runs, or be the browser, so nothing here waits for it
/// or ends it.
#[derive(Debug)]
pub(super) struct PageOpener {
    process: Child,
}

impl PageOpener {
    /// Start `command` in a process group of its own, so that neither the
    /// Ctrl-C of a terminal nor the end of the run reaches it. It gets no
    /// stream of the run: it would hold them open, and `xdg-open` prints an
    /// address it cannot open, which can hold a secret.
    pub(super) fn start(command: &mut Command) -> Result<Self, RunError> {
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        let process = command.spawn().map_err(|source| RunError::BrowserSpawn { source })?;
        Ok(Self { process })
    }

    /// Fail once the opener has ended without success.
    pub(super) fn check(&mut self) -> Result<(), RunError> {
        match self.process.try_wait()? {
            Some(status) if !status.success() => Err(RunError::BrowserNonZeroExit { status }),
            _ => Ok(()),
        }
    }
}

/// Open the page at `address` in the default browser.
pub(super) fn open_page(address: &str) -> Result<PageOpener, RunError> {
    let launch = browser_launch_command(std::env::consts::OS, address)?;
    PageOpener::start(Command::new(launch.program).args(&launch.args))
}

#[derive(Debug, PartialEq, Eq)]
struct BrowserLaunchCommand {
    program: &'static str,
    args: Vec<String>,
}

fn browser_launch_command(os: &str, url: &str) -> Result<BrowserLaunchCommand, RunError> {
    let launch = match os {
        "macos" => BrowserLaunchCommand {
            program: "open",
            args: vec![url.to_string()],
        },
        // `cmd /C start` would end the address at its first `&`, which starts
        // the next command there.
        "windows" => BrowserLaunchCommand {
            program: "rundll32",
            args: vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        },
        "linux" | "freebsd" | "openbsd" | "netbsd" | "dragonfly" => BrowserLaunchCommand {
            program: "xdg-open",
            args: vec![url.to_string()],
        },
        other => {
            return Err(RunError::UnsupportedBrowserHostOs { os: other.to_string() });
        }
    };
    Ok(launch)
}

#[cfg(test)]
#[path = "../tests/run/browser.rs"]
mod tests;
