use super::super::storage::{Artifact, Program};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) struct Workspace {
    directory: PathBuf,
}

impl Workspace {
    pub(super) fn new(home: &Path, id: &str) -> Result<Self, String> {
        let directory = home.join("workspaces").join(id);
        fs::create_dir_all(&directory)
            .map_err(|e| format!("create run workspace {}: {e}", directory.display()))?;
        Ok(Self { directory })
    }
    pub(super) fn prepare(&self, home: &Path, artifact: &Artifact) -> Result<Vec<Program>, String> {
        super::super::prepare::cache::verify_artifact(home, artifact)?;
        let source = home.join("artifacts").join(&artifact.id);
        let destination = self.directory.join(&artifact.id);
        if source.is_dir() && !destination.is_dir() {
            copy(&source, &destination)?;
        }
        artifact
            .programs
            .iter()
            .map(|program| {
                let remap = |path: &Path| {
                    path.strip_prefix(&source).map_or_else(
                        |_| path.to_path_buf(),
                        |relative| destination.join(relative),
                    )
                };
                let expand = |value: &str| {
                    value.replace(
                        source.to_string_lossy().as_ref(),
                        &destination.to_string_lossy(),
                    )
                };
                Ok(Program {
                    target: program.target.clone(),
                    executable: remap(&program.executable),
                    working_directory: remap(&program.working_directory),
                    arguments: program
                        .arguments
                        .iter()
                        .map(|value| expand(value))
                        .collect(),
                    environment: program
                        .environment
                        .iter()
                        .map(|(key, value)| (key.clone(), expand(value)))
                        .collect(),
                })
            })
            .collect()
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}
fn copy(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)
                .map_err(|e| format!("stage private benchmark input: {e}"))?;
        } else if kind.is_symlink() {
            let link = fs::read_link(entry.path()).map_err(|error| error.to_string())?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(link, target).map_err(|error| error.to_string())?;
            #[cfg(windows)]
            {
                if entry.path().is_dir() {
                    std::os::windows::fs::symlink_dir(link, target)
                        .map_err(|error| error.to_string())?;
                } else {
                    std::os::windows::fs::symlink_file(link, target)
                        .map_err(|error| error.to_string())?;
                }
            }
        } else {
            return Err(format!(
                "unsupported prepared input {}",
                entry.path().display()
            ));
        }
    }
    Ok(())
}
