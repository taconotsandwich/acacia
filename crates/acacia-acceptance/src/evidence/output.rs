use std::{
    env, fs,
    fs::OpenOptions,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

pub const EVIDENCE_ENV: &str = "ACACIA_ACCEPTANCE_EVIDENCE";

#[derive(Debug)]
pub struct EvidenceOutput {
    path: PathBuf,
    temporary_path: PathBuf,
    parent: PathBuf,
}

impl EvidenceOutput {
    pub fn prepare_from_env() -> Result<Self, String> {
        let value = env::var_os(EVIDENCE_ENV)
            .ok_or_else(|| format!("{EVIDENCE_ENV} must name an evidence output file"))?;
        if value.is_empty() {
            return Err(format!("{EVIDENCE_ENV} must not be empty"));
        }
        Self::prepare(PathBuf::from(value))
    }

    pub(crate) fn prepare(path: PathBuf) -> Result<Self, String> {
        let file_name = path
            .file_name()
            .ok_or_else(|| format!("evidence path {} has no file name", path.display()))?
            .to_string_lossy()
            .into_owned();
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_owned();
        fs::create_dir_all(&parent).map_err(|error| {
            format!(
                "create evidence parent directory {}: {error}",
                parent.display()
            )
        })?;
        let temporary_path = parent.join(format!(".{}.{}.tmp", file_name, std::process::id()));
        remove_if_present(&path)?;
        remove_if_present(&temporary_path)?;
        Ok(Self {
            path,
            temporary_path,
            parent,
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn publish(self, document: &[u8]) -> Result<(), String> {
        let result = self.write_and_rename(document);
        if result.is_err() {
            _ = fs::remove_file(&self.temporary_path);
        }
        result
    }

    fn write_and_rename(&self, document: &[u8]) -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.temporary_path)
            .map_err(|error| {
                format!(
                    "create temporary evidence {}: {error}",
                    self.temporary_path.display()
                )
            })?;
        file.write_all(document).map_err(|error| {
            format!(
                "write temporary evidence {}: {error}",
                self.temporary_path.display()
            )
        })?;
        file.sync_all().map_err(|error| {
            format!(
                "sync temporary evidence {}: {error}",
                self.temporary_path.display()
            )
        })?;
        drop(file);
        fs::rename(&self.temporary_path, &self.path).map_err(|error| {
            format!(
                "publish evidence {} -> {}: {error}",
                self.temporary_path.display(),
                self.path.display()
            )
        })?;
        sync_parent(&self.parent)?;
        let published = fs::read(&self.path).map_err(|error| {
            format!(
                "read published evidence {} for byte verification: {error}",
                self.path.display()
            )
        })?;
        if published != document {
            return Err(format!(
                "published evidence {} differs from the canonical document bytes",
                self.path.display()
            ));
        }
        Ok(())
    }
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove stale evidence {}: {error}", path.display())),
    }
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> Result<(), String> {
    let directory = OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|error| format!("open evidence parent {} for sync: {error}", path.display()))?;
    directory
        .sync_all()
        .map_err(|error| format!("sync evidence parent {}: {error}", path.display()))
}

#[cfg(not(unix))]
fn sync_parent(_: &Path) -> Result<(), String> {
    Ok(())
}
