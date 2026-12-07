use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::super::platform_build::environment::validated_scenario_directory;

pub(super) const SCENARIO_CARGO_HOME_DIRECTORY_NAME: &str = ".acacia-acceptance-cargo-home";
pub(super) const TARGET_DIRECTORY_NAME: &str = "acacia-acceptance-rust-facade";
const SHARED_CACHE_DIRECTORIES: [&str; 2] = ["registry", "git"];

#[derive(Clone, Debug, Eq, PartialEq)]
struct SharedCacheLink {
    name: &'static str,
    retained_target: Option<PathBuf>,
}

#[derive(Debug)]
pub(super) struct RetainedCargoInputs {
    retained_home: PathBuf,
    scenario_home: PathBuf,
    shared_caches: Vec<SharedCacheLink>,
    target_root: Option<PathBuf>,
    target_parent: Option<PathBuf>,
    target_directory: Option<tempfile::TempDir>,
    profile_dev_debug: Option<String>,
}

impl RetainedCargoInputs {
    pub(super) fn capture(
        retained_home: PathBuf,
        scenario_root: &Path,
        target_root: Option<PathBuf>,
        profile_dev_debug: Option<String>,
    ) -> Result<Self, String> {
        let retained_home = resolve_real_directory(&retained_home, "retained Cargo home")?;
        let scenario_root = resolve_real_directory(scenario_root, "scenario root")?;
        let scenario_home = prepare_scenario_cargo_home(&scenario_root)?;
        let shared_caches = prepare_shared_cache_links(&retained_home, &scenario_home)?;
        validate_profile_dev_debug(profile_dev_debug.as_deref())?;
        let target_root = target_root
            .as_deref()
            .map(|root| resolve_real_directory(root, "retained Cargo target root"))
            .transpose()?;
        let target_parent = target_root.as_deref().map(prepare_target_parent).transpose()?;
        let target_directory = target_parent
            .as_deref()
            .map(prepare_scenario_target_directory)
            .transpose()?;
        Ok(Self {
            retained_home,
            scenario_home,
            shared_caches,
            target_root,
            target_parent,
            target_directory,
            profile_dev_debug,
        })
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), String> {
        validate_real_canonical_directory(&self.retained_home, "retained Cargo home")?;
        validate_real_canonical_directory(&self.scenario_home, "scenario-owned Cargo home")?;
        require_no_root_authority(&self.scenario_home)?;
        for cache in &self.shared_caches {
            let link = self.scenario_home.join(cache.name);
            match &cache.retained_target {
                Some(target) => {
                    validate_real_canonical_directory(target, &format!("retained Cargo {} cache", cache.name))?;
                    validate_shared_cache_link(&link, target, cache.name)?;
                }
                None => validate_unshared_cache_entry(&link, cache.name)?,
            }
        }
        if let (Some(target_root), Some(target_parent), Some(target_directory)) =
            (&self.target_root, &self.target_parent, &self.target_directory)
        {
            validate_real_canonical_directory(target_root, "retained Cargo target root")?;
            validate_real_canonical_directory(target_parent, "retained Cargo target directory")?;
            let expected_parent = target_root.join(TARGET_DIRECTORY_NAME);
            if target_parent != &expected_parent {
                return Err(format!(
                    "retained Cargo target directory `{}` is not the dedicated child `{}`",
                    target_parent.display(),
                    expected_parent.display()
                ));
            }
            validate_real_canonical_directory(target_directory.path(), "scenario Cargo target directory")?;
            if target_directory.path().parent() != Some(target_parent.as_path()) {
                return Err(format!(
                    "scenario Cargo target directory `{}` is outside `{}`",
                    target_directory.path().display(),
                    target_parent.display()
                ));
            }
        }
        validate_profile_dev_debug(self.profile_dev_debug.as_deref())
    }

    pub(super) fn close(&mut self) -> Result<(), String> {
        if let Some(target_directory) = self.target_directory.take() {
            let path = target_directory.path().to_path_buf();
            target_directory
                .close()
                .map_err(|error| format!("remove scenario Cargo target directory `{}`: {error}", path.display()))?;
        }
        Ok(())
    }

    pub(super) fn home(&self) -> &Path {
        &self.scenario_home
    }

    pub(super) fn target_directory(&self) -> Option<&Path> {
        self.target_directory.as_ref().map(tempfile::TempDir::path)
    }

    pub(super) fn profile_dev_debug(&self) -> Option<&str> {
        self.profile_dev_debug.as_deref()
    }
}

fn prepare_scenario_cargo_home(scenario_root: &Path) -> Result<PathBuf, String> {
    let scenario_home = validated_scenario_directory(
        &scenario_root.join(SCENARIO_CARGO_HOME_DIRECTORY_NAME),
        "scenario-owned Cargo home",
    )?;
    require_no_root_authority(&scenario_home)?;
    Ok(scenario_home)
}

fn prepare_shared_cache_links(retained_home: &Path, scenario_home: &Path) -> Result<Vec<SharedCacheLink>, String> {
    let mut shared_caches = Vec::with_capacity(SHARED_CACHE_DIRECTORIES.len());
    for name in SHARED_CACHE_DIRECTORIES {
        let source = retained_home.join(name);
        let link = scenario_home.join(name);
        let retained_target = match source.symlink_metadata() {
            Ok(_) => {
                let target = resolve_real_directory(&source, &format!("retained Cargo {name} cache"))?;
                link_shared_cache_directory(&link, &target, name)?;
                Some(target)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                validate_unshared_cache_entry(&link, name)?;
                None
            }
            Err(error) => {
                return Err(format!(
                    "inspect retained Cargo {name} cache `{}`: {error}",
                    source.display()
                ));
            }
        };
        shared_caches.push(SharedCacheLink { name, retained_target });
    }
    Ok(shared_caches)
}

fn link_shared_cache_directory(link: &Path, target: &Path, name: &str) -> Result<(), String> {
    match link.symlink_metadata() {
        Ok(_) => validate_shared_cache_link(link, target, name),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(target, link)
                    .map_err(|error| format!("link scenario-owned Cargo {name} cache `{}`: {error}", link.display()))?;
            }
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_dir(target, link)
                    .map_err(|error| format!("link scenario-owned Cargo {name} cache `{}`: {error}", link.display()))?;
            }
            validate_shared_cache_link(link, target, name)
        }
        Err(error) => Err(format!(
            "inspect scenario-owned Cargo {name} cache `{}`: {error}",
            link.display()
        )),
    }
}

fn validate_shared_cache_link(link: &Path, expected_target: &Path, name: &str) -> Result<(), String> {
    let metadata = link.symlink_metadata().map_err(|error| {
        format!(
            "inspect scenario-owned Cargo {name} cache `{}`: {error}",
            link.display()
        )
    })?;
    if !metadata.file_type().is_symlink() {
        return Err(format!(
            "scenario-owned Cargo {name} cache `{}` is not a symlink",
            link.display()
        ));
    }
    let target = fs::read_link(link).map_err(|error| {
        format!(
            "read scenario-owned Cargo {name} cache link `{}`: {error}",
            link.display()
        )
    })?;
    if target != expected_target {
        return Err(format!(
            "scenario-owned Cargo {name} cache link `{}` points to `{}`, expected `{}`",
            link.display(),
            target.display(),
            expected_target.display()
        ));
    }
    let canonical = link.canonicalize().map_err(|error| {
        format!(
            "canonicalize scenario-owned Cargo {name} cache `{}`: {error}",
            link.display()
        )
    })?;
    if canonical != expected_target {
        return Err(format!(
            "scenario-owned Cargo {name} cache `{}` resolves to `{}`, expected `{}`",
            link.display(),
            canonical.display(),
            expected_target.display()
        ));
    }
    Ok(())
}

fn validate_unshared_cache_entry(path: &Path, name: &str) -> Result<(), String> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => Err(format!(
            "scenario-owned Cargo {name} cache `{}` is not a real directory",
            path.display()
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "inspect scenario-owned Cargo {name} cache `{}`: {error}",
            path.display()
        )),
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

fn prepare_target_parent(target_root: &Path) -> Result<PathBuf, String> {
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

fn prepare_scenario_target_directory(target_parent: &Path) -> Result<tempfile::TempDir, String> {
    let scenario_target = tempfile::Builder::new()
        .prefix("scenario-")
        .tempdir_in(target_parent)
        .map_err(|error| {
            format!(
                "create isolated scenario Cargo target directory under `{}`: {error}",
                target_parent.display()
            )
        })?;
    validate_real_canonical_directory(scenario_target.path(), "scenario Cargo target directory")?;
    Ok(scenario_target)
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
                    "scenario-owned Cargo home contains ambient Cargo {authority} at {}",
                    configuration.display()
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "inspect scenario-owned Cargo home configuration `{}`: {error}",
                    configuration.display()
                ));
            }
        }
    }
    Ok(())
}
