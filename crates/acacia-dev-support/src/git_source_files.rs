use std::{
    collections::BTreeSet,
    fmt, io,
    path::Path,
    process::{Command, ExitStatus, Output},
};

const LS_FILES_ARGS: [&str; 3] = ["ls-files", "--cached", "-z"];

#[derive(Debug)]
pub enum GitSourceFilesError {
    Spawn {
        label: String,
        source: io::Error,
    },
    NonZeroExit {
        label: String,
        status: ExitStatus,
    },
    NonUtf8Path {
        message: String,
        source: std::str::Utf8Error,
    },
}

impl fmt::Display for GitSourceFilesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn { label, source } => write!(f, "{label}: {source}"),
            Self::NonZeroExit { label, status } => write!(f, "{label} failed with {status}"),
            Self::NonUtf8Path { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for GitSourceFilesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn { source, .. } => Some(source),
            Self::NonUtf8Path { source, .. } => Some(source),
            Self::NonZeroExit { .. } => None,
        }
    }
}

pub fn enumerate<'a, T>(
    root: &Path,
    trailing_args: impl IntoIterator<Item = &'a str>,
    error_label: &str,
    non_utf8_error: &str,
    run: impl FnOnce(&mut Command) -> io::Result<Output>,
    mut select: impl FnMut(String) -> Option<T>,
) -> Result<BTreeSet<T>, GitSourceFilesError>
where
    T: Ord,
{
    let mut command = Command::new("git");
    command.current_dir(root).args(LS_FILES_ARGS).args(trailing_args);
    let output = run(&mut command).map_err(|source| GitSourceFilesError::Spawn {
        label: error_label.to_owned(),
        source,
    })?;
    if !output.status.success() {
        return Err(GitSourceFilesError::NonZeroExit {
            label: error_label.to_owned(),
            status: output.status,
        });
    }

    let mut files = BTreeSet::new();
    for bytes in output.stdout.split(|byte| *byte == 0) {
        if bytes.is_empty() {
            continue;
        }
        let relative = std::str::from_utf8(bytes).map_err(|source| GitSourceFilesError::NonUtf8Path {
            message: non_utf8_error.to_owned(),
            source,
        })?;
        if let Some(relative) = select(relative.to_string()) {
            files.insert(relative);
        }
    }
    Ok(files)
}

pub fn collect_workspace_files(
    root: &Path,
    predicate: impl Fn(&Path) -> bool,
) -> Result<Vec<std::path::PathBuf>, GitSourceFilesError> {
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
