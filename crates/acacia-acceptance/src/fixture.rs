#[cfg(test)]
mod tests;

use std::{
    env, fmt, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const PROJECT_MANIFEST: &str = "acacia.toml";
const TEMP_ATTEMPTS: u64 = 1_024;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub struct FixtureWorkspace {
    source_root: PathBuf,
    working_root: PathBuf,
    temp_dir: ScenarioTempDir,
}

impl FixtureWorkspace {
    pub fn copy_from(source_root: &Path) -> Result<Self, FixtureIsolationError> {
        require_directory(source_root, "fixture source root")?;
        let source_root = fs::canonicalize(source_root).map_err(|error| {
            FixtureIsolationError::new(format!(
                "canonicalize fixture source {}: {error}",
                source_root.display()
            ))
        })?;
        let temp_dir = ScenarioTempDir::create()?;
        let working_root = temp_dir.path().join("project");
        copy_directory(&source_root, &working_root)?;
        Ok(Self {
            source_root,
            working_root,
            temp_dir,
        })
    }

    #[must_use]
    pub fn source_root(&self) -> &Path {
        &self.source_root
    }

    #[must_use]
    pub fn working_root(&self) -> &Path {
        &self.working_root
    }

    #[must_use]
    pub fn scenario_root(&self) -> &Path {
        self.temp_dir.path()
    }
}

pub fn resolve_fixture_source(
    name: &str,
    local_fixtures: &Path,
    shared_samples: &Path,
) -> Result<PathBuf, FixtureIsolationError> {
    validate_fixture_name(name)?;
    let local = local_fixtures.join(name);
    match fs::symlink_metadata(&local) {
        Ok(_) => validate_project_source(&local),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            validate_project_source(&shared_samples.join(name))
        }
        Err(error) => Err(FixtureIsolationError::new(format!(
            "inspect local fixture source {}: {error}",
            local.display()
        ))),
    }
}

fn validate_fixture_name(name: &str) -> Result<(), FixtureIsolationError> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(FixtureIsolationError::new(format!(
            "fixture name `{name}` must contain only ASCII letters, digits, `-`, or `_`"
        )));
    }
    Ok(())
}

fn validate_project_source(path: &Path) -> Result<PathBuf, FixtureIsolationError> {
    require_directory(path, "fixture project root")?;
    require_regular_file(&path.join(PROJECT_MANIFEST), "fixture project manifest")?;
    fs::canonicalize(path).map_err(|error| {
        FixtureIsolationError::new(format!(
            "canonicalize fixture project {}: {error}",
            path.display()
        ))
    })
}

fn require_directory(path: &Path, label: &str) -> Result<(), FixtureIsolationError> {
    let metadata = symlink_metadata(path, label)?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is a symbolic link",
            path.display()
        )));
    }
    if !file_type.is_dir() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is not a directory",
            path.display()
        )));
    }
    Ok(())
}

fn require_regular_file(path: &Path, label: &str) -> Result<(), FixtureIsolationError> {
    let metadata = symlink_metadata(path, label)?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is a symbolic link",
            path.display()
        )));
    }
    if !file_type.is_file() {
        return Err(FixtureIsolationError::new(format!(
            "{label} {} is not a regular file",
            path.display()
        )));
    }
    Ok(())
}

fn symlink_metadata(path: &Path, label: &str) -> Result<fs::Metadata, FixtureIsolationError> {
    fs::symlink_metadata(path).map_err(|error| {
        FixtureIsolationError::new(format!("inspect {label} {}: {error}", path.display()))
    })
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), FixtureIsolationError> {
    require_directory(source, "fixture directory")?;
    fs::create_dir(destination).map_err(|error| {
        FixtureIsolationError::new(format!(
            "create isolated fixture directory {}: {error}",
            destination.display()
        ))
    })?;

    let mut entries = fs::read_dir(source)
        .map_err(|error| {
            FixtureIsolationError::new(format!(
                "read fixture directory {}: {error}",
                source.display()
            ))
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            FixtureIsolationError::new(format!(
                "enumerate fixture directory {}: {error}",
                source.display()
            ))
        })?;
    entries.sort_by_key(fs::DirEntry::file_name);

    for entry in entries {
        let source_entry = entry.path();
        let destination_entry = destination.join(entry.file_name());
        let metadata = fs::symlink_metadata(&source_entry).map_err(|error| {
            FixtureIsolationError::new(format!(
                "inspect fixture entry {}: {error}",
                source_entry.display()
            ))
        })?;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(FixtureIsolationError::new(format!(
                "fixture entry {} is a symbolic link",
                source_entry.display()
            )));
        }
        if file_type.is_dir() {
            copy_directory(&source_entry, &destination_entry)?;
        } else if file_type.is_file() {
            copy_regular_file(&source_entry, &destination_entry, &metadata)?;
        } else {
            return Err(FixtureIsolationError::new(format!(
                "fixture entry {} is not a regular file or directory",
                source_entry.display()
            )));
        }
    }
    Ok(())
}

fn copy_regular_file(
    source: &Path,
    destination: &Path,
    metadata: &fs::Metadata,
) -> Result<(), FixtureIsolationError> {
    let copied = fs::copy(source, destination).map_err(|error| {
        FixtureIsolationError::new(format!(
            "copy fixture file {} to {}: {error}",
            source.display(),
            destination.display()
        ))
    })?;
    if copied != metadata.len() {
        return Err(FixtureIsolationError::new(format!(
            "fixture file {} changed size while being copied: expected {} bytes, copied {copied}",
            source.display(),
            metadata.len()
        )));
    }
    fs::set_permissions(destination, metadata.permissions()).map_err(|error| {
        FixtureIsolationError::new(format!(
            "preserve fixture permissions on {}: {error}",
            destination.display()
        ))
    })
}

#[derive(Debug)]
struct ScenarioTempDir {
    path: PathBuf,
}

impl ScenarioTempDir {
    fn create() -> Result<Self, FixtureIsolationError> {
        Self::create_under(&env::temp_dir())
    }

    fn create_under(parent: &Path) -> Result<Self, FixtureIsolationError> {
        for _ in 0..TEMP_ATTEMPTS {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                "acacia-acceptance-fixture-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    let canonical = match fs::canonicalize(&path) {
                        Ok(canonical) => canonical,
                        Err(error) => {
                            _ = fs::remove_dir(&path);
                            return Err(FixtureIsolationError::new(format!(
                                "canonicalize scenario fixture directory {}: {error}",
                                path.display()
                            )));
                        }
                    };
                    return Ok(Self { path: canonical });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(FixtureIsolationError::new(format!(
                        "create scenario fixture directory {}: {error}",
                        path.display()
                    )));
                }
            }
        }
        Err(FixtureIsolationError::new(format!(
            "could not create a unique scenario fixture directory under {}",
            parent.display()
        )))
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScenarioTempDir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixtureIsolationError {
    message: String,
}

impl FixtureIsolationError {
    fn new(message: String) -> Self {
        Self { message }
    }
}

impl fmt::Display for FixtureIsolationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FixtureIsolationError {}
