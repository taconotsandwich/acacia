use std::path::{Path, PathBuf};

pub(super) fn rust_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let files = crate::git_source_files::enumerate(
        root,
        ["*.rs"],
        "list Rust source files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = PathBuf::from(relative);
            root.join(&relative).is_file().then_some(relative)
        },
    )?;
    Ok(files.into_iter().collect())
}
