use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const MANIFEST_NAME: &str = "Cargo.toml";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum CargoProcessAction {
    ResolveReviewedLock,
    Metadata,
    Build,
    RunReviewedProbe,
}

impl CargoProcessAction {
    pub(super) fn configure(
        self,
        command: &mut Command,
        filesystem_root: &Path,
    ) -> Result<(), String> {
        let manifest = validated_manifest(filesystem_root)?;
        command
            .args(self.arguments())
            .arg("--manifest-path")
            .arg(manifest)
            .current_dir(filesystem_root);
        Ok(())
    }

    const fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::ResolveReviewedLock => &["metadata", "--format-version=1", "--offline"],
            Self::Metadata => &["metadata", "--format-version=1", "--offline", "--frozen"],
            Self::Build => &["build", "--quiet", "--offline", "--frozen"],
            Self::RunReviewedProbe => &["run", "--quiet", "--offline", "--frozen"],
        }
    }
}

fn validated_manifest(filesystem_root: &Path) -> Result<PathBuf, String> {
    let manifest = filesystem_root.join(MANIFEST_NAME);
    let metadata = fs::symlink_metadata(&manifest).map_err(|error| {
        format!(
            "inspect reviewed Cargo manifest `{}`: {error}",
            manifest.display()
        )
    })?;
    if !metadata.file_type().is_file() {
        return Err(format!(
            "reviewed Cargo manifest `{}` is not a real file",
            manifest.display()
        ));
    }
    let canonical = manifest.canonicalize().map_err(|error| {
        format!(
            "canonicalize reviewed Cargo manifest `{}`: {error}",
            manifest.display()
        )
    })?;
    if canonical != manifest {
        return Err(format!(
            "reviewed Cargo manifest `{}` is not canonical `{}`",
            manifest.display(),
            canonical.display()
        ));
    }
    Ok(manifest)
}
