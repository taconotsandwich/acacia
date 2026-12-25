//! The files of the open project the extensions log to and read: a test
//! reads back what the extensions it drives did, and steers them through
//! files it writes into its own project.

use std::{cell::RefCell, io::Write, path::PathBuf};

use acacia_editor_rs::EditorContext;

thread_local! {
    // The revision of the session that runs on this thread, read from the
    // project's `revision` file at its first line and kept until it
    // unloads, so a session a reload retires logs as the one it was.
    static REVISION: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The file `name` of the open project, or `None` outside a callback or
/// without a project.
pub(crate) fn project_file(name: &str) -> Option<PathBuf> {
    let context = EditorContext::current().ok()?;
    Some(context.project_root()?.join(name))
}

/// The text of the project file `name`, empty when there is none.
pub(crate) fn read(name: &str) -> String {
    project_file(name)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// Whether the project's test turned on `name`, one of the parts its
/// `fixture-parts` file lists. A part that is off declares its extensions
/// but leaves the session alone: it logs nothing and refuses nothing.
pub(crate) fn part(name: &str) -> bool {
    read("fixture-parts").split_whitespace().any(|part| part == name)
}

/// Append `line` to the project file `file`.
pub(crate) fn append(file: &str, line: &str) {
    let Some(path) = project_file(file) else {
        return;
    };
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    // One write per line, so lines appended from other threads never interleave.
    file.write_all(format!("{line}\n").as_bytes()).unwrap();
}

/// Log `name` to the project's `calls.txt` as `<revision>:<name>`, the
/// revision `first` when the project names none.
pub(crate) fn record(name: &str) {
    if project_file("calls.txt").is_none() {
        return;
    }
    let revision = REVISION.with(|revision| {
        revision
            .borrow_mut()
            .get_or_insert_with(|| match read("revision").trim() {
                "" => "first".to_owned(),
                named => named.to_owned(),
            })
            .clone()
    });
    append("calls.txt", &format!("{revision}:{name}"));
}

/// Forget the revision of the session that has just unloaded.
pub(crate) fn forget_revision() {
    REVISION.with(|revision| revision.borrow_mut().take());
}
