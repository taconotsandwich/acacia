use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) const TARGET_DIRECTORY_NAME: &str = "acacia-acceptance-rust-facade";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RetainedCargoInputs {
    home: PathBuf,
    target_root: Option<PathBuf>,
    target_directory: Option<PathBuf>,
    profile_dev_debug: Option<String>,
}

impl RetainedCargoInputs {
    pub(super) fn capture(
        home: PathBuf,
        target_root: Option<PathBuf>,
        profile_dev_debug: Option<String>,
    ) -> Result<Self, String> {
        let home = resolve_real_directory(&home, "retained Cargo home")?;
        require_no_root_authority(&home)?;
        validate_profile_dev_debug(profile_dev_debug.as_deref())?;
        let target_root = target_root
            .as_deref()
            .map(|root| resolve_real_directory(root, "retained Cargo target root"))
            .transpose()?;
        let target_directory = target_root.as_deref().map(prepare_target_directory).transpose()?;
        Ok(Self {
            home,
            target_root,
            target_directory,
            profile_dev_debug,
        })
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), String> {
        validate_real_canonical_directory(&self.home, "retained Cargo home")?;
        require_no_root_authority(&self.home)?;
        if let (Some(target_root), Some(target_directory)) = (&self.target_root, &self.target_directory) {
            validate_real_canonical_directory(target_root, "retained Cargo target root")?;
            validate_real_canonical_directory(target_directory, "retained Cargo target directory")?;
            let expected = target_root.join(TARGET_DIRECTORY_NAME);
            if target_directory != &expected {
                return Err(format!(
                    "retained Cargo target directory `{}` is not the dedicated child `{}`",
                    target_directory.display(),
                    expected.display()
                ));
            }
        }
        validate_profile_dev_debug(self.profile_dev_debug.as_deref())
    }

    pub(super) fn home(&self) -> &Path {
        &self.home
    }

    pub(super) fn target_directory(&self) -> Option<&Path> {
        self.target_directory.as_deref()
    }

    pub(super) fn profile_dev_debug(&self) -> Option<&str> {
        self.profile_dev_debug.as_deref()
    }
}

fn validate_profile_dev_debug(profile_dev_debug: Option<&str>) -> Result<(), String> {
    let Some(value) = profile_dev_debug else {
        return Ok(());
    };
    if matches!(
        value,
        "0" | "1" | "2" | "false" | "true" | "none" | "limited" | "full" | "line-directives-only" | "line-tables-only"
    ) {
        Ok(())
    } else {
        Err(format!(
            "retained Cargo dev-profile debug setting `{value}` is not recognized"
        ))
    }
}

fn prepare_target_directory(target_root: &Path) -> Result<PathBuf, String> {
    let candidate = target_root.join(TARGET_DIRECTORY_NAME);
    match candidate.symlink_metadata() {
        Ok(metadata) if !metadata.file_type().is_dir() => {
            return Err(format!(
                "retained Cargo target directory `{}` is not a real directory",
                candidate.display()
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => match fs::create_dir(&candidate) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(format!(
                    "create retained Cargo target directory `{}`: {error}",
                    candidate.display()
                ));
            }
        },
        Err(error) => {
            return Err(format!(
                "inspect retained Cargo target directory `{}`: {error}",
                candidate.display()
            ));
        }
    }
    validate_real_canonical_directory(&candidate, "retained Cargo target directory")?;
    Ok(candidate)
}

/// Resolves every symlink in a retained directory's path, the final
/// component included, once. The canonical real directory is what is stored
/// and what every later comparison uses, so a symlink retargeted afterwards
/// no longer matches.
fn resolve_real_directory(path: &Path, label: &str) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("{label} `{}` is not absolute", path.display()));
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("canonicalize {label} `{}`: {error}", path.display()))?;
    validate_real_canonical_directory(&canonical, label)?;
    Ok(canonical)
}

fn validate_real_canonical_directory(path: &Path, label: &str) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(format!("{label} `{}` is not absolute", path.display()));
    }
    let metadata = path
        .symlink_metadata()
        .map_err(|error| format!("inspect {label} `{}`: {error}", path.display()))?;
    if !metadata.file_type().is_dir() {
        return Err(format!("{label} `{}` is not a real directory", path.display()));
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("canonicalize {label} `{}`: {error}", path.display()))?;
    if canonical != path {
        return Err(format!(
            "{label} `{}` is not canonical `{}`",
            path.display(),
            canonical.display()
        ));
    }
    Ok(())
}

fn require_no_root_authority(cargo_home: &Path) -> Result<(), String> {
    for (file_name, authority) in [
        ("config", "configuration"),
        ("config.toml", "configuration"),
        ("credentials", "credentials"),
        ("credentials.toml", "credentials"),
    ] {
        let configuration = cargo_home.join(file_name);
        match configuration.symlink_metadata() {
            Ok(_) => {
                return Err(format!(
                    "retained Cargo home contains ambient Cargo {authority} at {}",
                    configuration.display()
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "inspect retained Cargo home configuration `{}`: {error}",
                    configuration.display()
                ));
            }
        }
    }
    Ok(())
}
