#[cfg(test)]
use std::ffi::OsStr;
use std::{env, process::ExitCode};
#[cfg(all(test, target_os = "macos"))]
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(all(test, target_os = "macos"))]
use acacia_dev_support::workspace_root;
#[cfg(all(test, target_os = "macos"))]
use acacia_paths::install::{Bundle, Tool};
#[cfg(all(test, target_os = "macos"))]
use wait_timeout::ChildExt;

mod probe;
mod ui_session;

#[cfg(all(test, target_os = "macos"))]
use self::ui_session::macos_gui_session_unavailable;
#[cfg(test)]
use self::ui_session::{linux_kde_session_unavailable_from, macos_gui_session_unavailable_from};

// A probe reports unavailable apart from failed, which needs its own exit
// status rather than the one failure every other task shares.
fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    probe::probe(&args)
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
