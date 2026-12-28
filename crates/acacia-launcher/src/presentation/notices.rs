//! What the launcher says until it is dismissed or stops being true: across
//! the top of the project list about the launcher as a whole, and at the top
//! of the inspector about one project.

use std::path::{Path, PathBuf};

use crate::LauncherError;
use crate::store::SetAside;

/// How much a notice matters: a warning leaves everything working, an error
/// says something cannot be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    Warn,
    Error,
}

impl NoticeTone {
    pub fn name(self) -> &'static str {
        match self {
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// What a notice's button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    /// Show `path` in the file manager, from a button called `label`.
    Reveal { label: &'static str, path: PathBuf },
    /// Go to Settings, where the projects folder is chosen.
    OpenSettings,
}

impl NoticeAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Reveal { label, .. } => label,
            Self::OpenSettings => "Change",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub tone: NoticeTone,
    pub text: String,
    pub action: Option<NoticeAction>,
    /// Whether Dismiss takes it away. One that holds as long as its cause
    /// does has no Dismiss.
    pub dismissable: bool,
}

/// A settings or state file the launcher could not read, and set aside to
/// start with defaults in its place.
pub fn set_aside(entry: &SetAside) -> Notice {
    Notice {
        tone: NoticeTone::Warn,
        text: format!(
            "Couldn't read {} ({}). Set it aside as {} and started fresh.",
            file_name(&entry.file),
            first_and_last_line(&entry.error),
            file_name(&entry.moved_to),
        ),
        action: Some(NoticeAction::Reveal {
            label: "Reveal",
            path: entry.moved_to.clone(),
        }),
        dismissable: true,
    }
}

/// The editor beside the launcher could not be found, so no project opens,
/// or its package list could not be read, so projects open unchecked.
pub fn editor_problem(error: &LauncherError) -> Notice {
    match error {
        LauncherError::EditorNotFound(path) => Notice {
            tone: NoticeTone::Error,
            text: format!("No editor found at {path}. Projects cannot be opened."),
            action: None,
            dismissable: false,
        },
        error => Notice {
            tone: NoticeTone::Warn,
            text: format!("Can't read the editor's package list: {error}. Package checks are off."),
            action: None,
            dismissable: true,
        },
    }
}

/// The projects folder is gone; `root` is how the launcher writes it.
pub fn root_missing(root: &str) -> Notice {
    Notice {
        tone: NoticeTone::Warn,
        text: format!("Projects folder not found: {root}"),
        action: Some(NoticeAction::OpenSettings),
        dismissable: false,
    }
}

/// A folder the launcher could not add to the list: most often one that is
/// not a project at all.
pub fn import_failed(path: &Path, error: &LauncherError) -> Notice {
    let text = if path.is_dir()
        && matches!(
            acacia_project::manifest::find_project_manifest(path),
            Err(acacia_project::manifest::ManifestError::NotFound(_))
        ) {
        format!("Not an Acacia project: {} has no .acaprj manifest", path.display())
    } else {
        format!("Couldn't import {}: {error}", path.display())
    };
    Notice {
        tone: NoticeTone::Warn,
        text,
        action: None,
        dismissable: true,
    }
}

/// The editor of a project that opened exited with `crash`, an exit code or
/// a signal; `log` is the editor's log, when there is one.
pub fn editor_crashed(name: &str, crash: &str, log: Option<PathBuf>) -> Notice {
    Notice {
        tone: NoticeTone::Error,
        text: format!("The editor for {name} quit unexpectedly ({crash})"),
        action: log.map(|path| NoticeAction::Reveal {
            label: "View log",
            path,
        }),
        dismissable: true,
    }
}

/// A project whose folder could not be moved to the Trash.
pub fn trash_failed(name: &str, error: &LauncherError) -> Notice {
    Notice {
        tone: NoticeTone::Error,
        text: format!("Couldn't move {name} to the Trash: {error}"),
        action: None,
        dismissable: true,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// A parse error on one line: where it is, from its first line, and what is
/// wrong, from its last. TOML's errors quote the line between the two.
fn first_and_last_line(error: &str) -> String {
    let mut lines = error.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.next().unwrap_or_default();
    match lines.next_back() {
        Some(last) => format!("{first}: {last}"),
        None => first.to_owned(),
    }
}

#[cfg(test)]
#[path = "../tests/presentation/notices.rs"]
mod tests;
