use std::{
    collections::BTreeSet,
    io,
    path::Path,
    process::{Command, Output},
};

const LS_FILES_ARGS: [&str; 5] = [
    "ls-files",
    "--cached",
    "--others",
    "--exclude-standard",
    "-z",
];

pub(crate) fn enumerate<'a, T>(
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
    command
        .current_dir(root)
        .args(LS_FILES_ARGS)
        .args(trailing_args);
    let output = run(&mut command).map_err(|error| format!("{error_label}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{error_label} failed with {}", output.status));
    }

    let mut files = BTreeSet::new();
    for bytes in output.stdout.split(|byte| *byte == 0) {
        // Git prints an untracked nested repository as one `path/` entry and
        // does not descend into it, so the entry names no source file.
        if bytes.is_empty() || bytes.ends_with(b"/") {
            continue;
        }
        let relative = std::str::from_utf8(bytes).map_err(|_| non_utf8_error.to_string())?;
        if let Some(relative) = select(relative.to_string()) {
            files.insert(relative);
        }
    }
    Ok(files)
}

#[cfg(test)]
#[path = "tests/git_source_files/mod.rs"]
mod tests;
