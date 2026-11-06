use std::{env, process::ExitCode};
#[cfg(test)]
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(test)]
use acacia_dev_support::workspace_root;
#[cfg(test)]
use acacia_paths::install::{Bundle, Tool};
#[cfg(test)]
use wait_timeout::ChildExt;

mod probe;
mod ui_session;

#[cfg(test)]
use self::ui_session::{
    linux_kde_session_unavailable, linux_kde_session_unavailable_from,
    macos_gui_session_unavailable, macos_gui_session_unavailable_from,
};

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
