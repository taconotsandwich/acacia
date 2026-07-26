use std::{
    env, fs,
    fs::OpenOptions,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use super::AutomatedEvidenceEnvelope;

pub const EVIDENCE_ENV: &str = "ACACIA_ACCEPTANCE_EVIDENCE";

#[derive(Debug)]
pub struct EvidenceOutput {
    path: PathBuf,
    temporary_path: PathBuf,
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
            .ok_or_else(|| format!("evidence path {} has no file name", path.display()))?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if !parent.is_dir() {
            return Err(format!(
                "evidence parent directory {} does not exist",
                parent.display()
            ));
        }
        let temporary_path = parent.join(format!(
            ".{}.{}.tmp",
            file_name.to_string_lossy(),
            std::process::id()
        ));
        remove_if_present(&path)?;
        remove_if_present(&temporary_path)?;
        Ok(Self {
            path,
            temporary_path,
        })
    }

    pub fn publish(&self, envelope: &AutomatedEvidenceEnvelope) -> Result<(), String> {
        let result = self.write_and_rename(envelope);
        if result.is_err() {
            _ = fs::remove_file(&self.temporary_path);
            _ = fs::remove_file(&self.path);
        }
        result
    }

    fn write_and_rename(&self, envelope: &AutomatedEvidenceEnvelope) -> Result<(), String> {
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
        file.write_all(envelope.encode().as_bytes())
            .map_err(|error| {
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
        })
    }
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove stale evidence {}: {error}", path.display())),
    }
}
