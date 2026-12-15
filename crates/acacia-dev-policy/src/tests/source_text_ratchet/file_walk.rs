use std::path::{Path, PathBuf};

pub(super) fn workspace_files<const N: usize>(root: &Path, patterns: [&str; N]) -> Result<Vec<PathBuf>, String> {
    let files = acacia_dev_support::git_source_files::enumerate(
        root,
        patterns,
        "list workspace files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = PathBuf::from(relative);
            root.join(&relative).is_file().then_some(relative)
        },
    )
    .map_err(|error| error.to_string())?;
    Ok(files.into_iter().collect())
}
