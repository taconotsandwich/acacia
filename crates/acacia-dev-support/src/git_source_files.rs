use std::{
    collections::BTreeSet,
    io,
    path::Path,
    process::{Command, Output},
};

const LS_FILES_ARGS: [&str; 3] = ["ls-files", "--cached", "-z"];

pub fn enumerate<'a, T>(
    root: &Path,
    trailing_args: impl IntoIterator<Item = &'a str>,
    error_label: &str,
    non_utf8_error: &str,
    run: impl FnOnce(&mut Command) -> io::Result<Output>,
    mut select: impl FnMut(String) -> Option<T>,
) -> Result<BTreeSet<T>, String>
where
    T: Ord,
{
    let mut command = Command::new("git");
    command.current_dir(root).args(LS_FILES_ARGS).args(trailing_args);
    let output = run(&mut command).map_err(|error| format!("{error_label}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{error_label} failed with {}", output.status));
    }

    let mut files = BTreeSet::new();
    for bytes in output.stdout.split(|byte| *byte == 0) {
        if bytes.is_empty() {
            continue;
        }
        let relative = std::str::from_utf8(bytes).map_err(|_| non_utf8_error.to_string())?;
        if let Some(relative) = select(relative.to_string()) {
            files.insert(relative);
        }
    }
    Ok(files)
}

pub fn collect_workspace_files(
    root: &Path,
    predicate: impl Fn(&Path) -> bool,
) -> Result<Vec<std::path::PathBuf>, String> {
    let files = enumerate(
        root,
        [],
        "list workspace files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = std::path::PathBuf::from(relative);
            (root.join(&relative).is_file() && predicate(&relative)).then_some(relative)
        },
    )?;
    Ok(files.into_iter().collect())
}

#[cfg(test)]
#[path = "tests/git_source_files/mod.rs"]
mod tests;
