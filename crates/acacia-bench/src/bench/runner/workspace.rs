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
    pub(super) fn prepare(
        &self,
        home: &Path,
        artifact: &Artifact,
        role: &str,
    ) -> Result<Vec<Program>, String> {
        super::super::prepare::cache::verify_artifact(home, artifact)?;
        let source = artifact.directory.clone();
        let destination = self.directory.join(role).join(&artifact.id);
        if source.is_dir() && !destination.is_dir() {
            copy(&source, &destination)?;
        }
        artifact
            .programs
            .iter()
            .map(|program| {
                let mut program = program.relocate(&source, &destination);
                program.environment.insert(
                    "ACACIA_BENCH_WORKSPACE".into(),
                    super::super::storage::ProgramValue::path(&destination),
                );
                Ok(program)
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "../../tests/bench/storage/snapshots.rs"]
mod tests;
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}
pub(in crate::bench) fn copy(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|e| {
        format!(
            "stage {} to {}: {e}",
            source.display(),
            destination.display()
        )
    })?;
    for entry in fs::read_dir(source).map_err(|e| {
        format!(
            "stage {} to {}: {e}",
            source.display(),
            destination.display()
        )
    })? {
        let entry = entry.map_err(|e| {
            format!(
                "stage {} to {}: {e}",
                source.display(),
                destination.display()
            )
        })?;
        let kind = entry.file_type().map_err(|e| {
            format!(
                "stage {} to {}: {e}",
                source.display(),
                destination.display()
            )
        })?;
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target).map_err(|e| {
                format!(
                    "stage private benchmark input {} to {}: {e}",
                    source.display(),
                    destination.display()
                )
            })?;
        } else if kind.is_symlink() {
            let link = fs::read_link(entry.path()).map_err(|error| {
                format!(
                    "stage link {} to {}: {error}",
                    source.display(),
                    destination.display()
                )
            })?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(link, target).map_err(|error| {
                format!(
                    "stage link {} to {}: {error}",
                    source.display(),
                    destination.display()
                )
            })?;
            #[cfg(windows)]
            {
                if entry.path().is_dir() {
                    std::os::windows::fs::symlink_dir(link, target).map_err(|error| {
                        format!(
                            "stage link {} to {}: {error}",
                            source.display(),
                            destination.display()
                        )
                    })?;
                } else {
                    std::os::windows::fs::symlink_file(link, target).map_err(|error| {
                        format!(
                            "stage link {} to {}: {error}",
                            source.display(),
                            destination.display()
                        )
                    })?;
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
