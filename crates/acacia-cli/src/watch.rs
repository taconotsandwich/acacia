//! `--watch`: run a command again whenever what it reads changes.
//!
//! The command runs as a child of this process, as typed but for the flag, so a
//! watched run is the same pipeline as any other. A command still running when its
//! inputs change, such as a launched game, is cancelled first, wherever it runs.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_fs::watch::{
    EventWatcher,
    notify::{self, EventKind, RecursiveMode, event::ModifyKind},
};
use acacia_process_supervisor::{ProcessContainment, child_has_exited};
use acacia_project::ignore::{ACACIA_IGNORE_FILE, ProjectIgnore};

use crate::{error::CliError, routes};

/// How long files must hold still before they count as changed, so that a save
/// touching many files runs the command once.
const QUIET: Duration = Duration::from_millis(300);

const POLL: Duration = Duration::from_millis(50);

/// How long a cancelled command gets to end before it is killed. It gives a child
/// of its own five seconds.
const CANCEL_GRACE: Duration = Duration::from_secs(10);

/// What a command reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    File(PathBuf),
    /// Any `<name>.acaprj` project manifest directly inside this project root.
    ManifestDir(PathBuf),
    Tree(PathBuf),
}

impl Input {
    fn canonicalized(&self) -> std::io::Result<Self> {
        match self {
            Self::File(path) => {
                let path = std::path::absolute(path)?;
                match (path.parent(), path.file_name()) {
                    // Keep the leaf name: replacements and removals must match
                    // even when the file does not exist anymore.
                    (Some(parent), Some(name)) => Ok(Self::File(parent.canonicalize()?.join(name))),
                    _ => Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "a watched file must have a file name",
                    )),
                }
            }
            Self::ManifestDir(dir) => Ok(Self::ManifestDir(dir.canonicalize()?)),
            Self::Tree(path) => Ok(Self::Tree(path.canonicalize()?)),
        }
    }

    /// Editors save by replacing a file, which ends a watch on the file itself, so
    /// a file is watched through its directory.
    fn watched(&self) -> Option<(&Path, RecursiveMode)> {
        match self {
            Self::File(path) => path.parent().map(|parent| (parent, RecursiveMode::NonRecursive)),
            Self::ManifestDir(dir) => Some((dir, RecursiveMode::NonRecursive)),
            Self::Tree(path) => Some((path, RecursiveMode::Recursive)),
        }
    }

    fn covers(&self, path: &Path) -> bool {
        match self {
            Self::File(file) => path == file,
            Self::ManifestDir(dir) => {
                path.parent() == Some(dir.as_path()) && acacia_project::manifest::is_project_manifest_path(path)
            }
            Self::Tree(tree) => path
                .strip_prefix(tree)
                .is_ok_and(|inside| !inside.components().any(|part| is_generated(part.as_os_str()))),
        }
    }
}

/// Hidden files and the output tools leave beside the sources, which a build
/// writes itself and which would otherwise run it again forever.
fn is_generated(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        (name.starts_with('.') && name != ACACIA_IGNORE_FILE)
            || matches!(name, "bin" | "obj" | "target")
            || name == acacia_paths::PROJECT_MACHINE_LOCAL_DIR
            || name == acacia_paths::PROJECT_BUILDS_DIR
    })
}

/// What a command working on the project at `project` reads.
pub fn project_inputs(project: &Path) -> Vec<Input> {
    let project = std::path::absolute(project).unwrap_or_else(|_| project.to_owned());
    let mut inputs = vec![
        Input::ManifestDir(project.clone()),
        Input::File(project.join(ACACIA_IGNORE_FILE)),
    ];
    inputs.extend(
        ["assets", "ProjectSettings"]
            .map(|tree| project.join(tree))
            .into_iter()
            .filter(|tree| tree.is_dir())
            .map(Input::Tree),
    );
    inputs
}

fn ignore_root(inputs: &[Input]) -> Option<&Path> {
    inputs.iter().find_map(|input| match input {
        Input::File(path) if path.file_name().and_then(|name| name.to_str()) == Some(ACACIA_IGNORE_FILE) => {
            path.parent()
        }
        _ => None,
    })
}

/// Run this process's own command line, less `--watch`, until Ctrl-C, again each
/// time an input changes.
pub fn rerun_on_change(inputs: &[Input]) -> Result<(), CliError> {
    let program = std::env::current_exe()?;
    let arguments: Vec<_> = std::env::args_os()
        .skip(1)
        .filter(|argument| argument != "--watch")
        .collect();
    let stop = routes::interruption()?;
    run_until_stopped(
        || {
            let mut command = Command::new(&program);
            command.arg("--cancel-on-stdin-close").args(&arguments);
            command
        },
        inputs,
        &stop,
        CANCEL_GRACE,
    )
}

/// Run `command`, which is to stop within `grace` of the end of its standard
/// input, until `stop` is set, again each time an input changes.
fn run_until_stopped(
    command: impl Fn() -> Command,
    inputs: &[Input],
    stop: &AtomicBool,
    grace: Duration,
) -> Result<(), CliError> {
    let inputs = inputs
        .iter()
        .map(Input::canonicalized)
        .collect::<std::io::Result<Vec<_>>>()?;
    let watch_error = |source: notify::Error| CliError::WatchFiles { source };
    let mut watcher = EventWatcher::new(QUIET).map_err(watch_error)?;
    for (path, mode) in inputs.iter().filter_map(Input::watched) {
        watcher.watch(path, mode).map_err(watch_error)?;
    }
    let ignore_dir = ignore_root(&inputs).map(Path::to_path_buf);
    loop {
        let ignore = ignore_dir.as_deref().map(|root| match ProjectIgnore::load(root) {
            Ok(rules) => rules,
            Err(error) => {
                eprintln!("warning: could not load .acaciaignore: {error}");
                ProjectIgnore::empty(root)
            }
        });
        // In a group of its own, so stopping it stops whatever it launched. The
        // pipe also ends when this process dies.
        let mut command = command();
        acacia_process_supervisor::propagate_trace_env(&mut command);
        let (mut child, containment) = ProcessContainment::spawn(command.stdin(Stdio::piped()))?;
        let mut running = true;
        let changed = loop {
            if stop.load(Ordering::SeqCst) {
                break None;
            }
            if let Some(path) = changed_input(&watcher, &inputs, ignore.as_ref()) {
                break Some(path);
            }
            if running && child_has_exited(&mut child)? {
                running = false;
                eprintln!("watching for changes; press Ctrl-C to stop");
            }
            std::thread::sleep(POLL);
        };
        drop(child.stdin.take());
        if running {
            wait_for_exit(&mut child, grace)?;
        }
        if !containment.is_empty()? {
            containment.terminate()?;
        }
        if running {
            child.wait()?;
        }
        let Some(path) = changed else {
            return Ok(());
        };
        eprintln!("{} changed; running again", path.display());
    }
}

/// Wait for the end of `child`, but no longer than `grace`.
fn wait_for_exit(child: &mut Child, grace: Duration) -> std::io::Result<()> {
    let deadline = Instant::now() + grace;
    while !child_has_exited(child)? && Instant::now() < deadline {
        std::thread::sleep(POLL);
    }
    Ok(())
}

/// The first input to have changed since the last look. Reading a file is an
/// event too, and the command reads them all, so only writes count.
fn changed_input(watcher: &EventWatcher, inputs: &[Input], ignore: Option<&ProjectIgnore>) -> Option<PathBuf> {
    watcher
        .drain()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|event| {
            matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_)
            ) && !matches!(event.kind, EventKind::Modify(ModifyKind::Metadata(_)))
        })
        .flat_map(|event| event.event.paths)
        .find(|path| {
            inputs.iter().any(|input| input.covers(path))
                && !ignore.is_some_and(|rules| rules.is_ignored(path, path.is_dir()))
        })
}

#[cfg(test)]
#[path = "tests/watch/mod.rs"]
mod tests;
