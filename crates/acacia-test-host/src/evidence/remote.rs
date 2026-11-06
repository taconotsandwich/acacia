use std::{
    collections::BTreeMap,
    path::{Component, Path},
    sync::Arc,
};

use acacia_test::{
    EVIDENCE_CHUNK_BYTES, EVIDENCE_MAX_FILE_BYTES, EVIDENCE_MAX_TRANSFER_BYTES, EvidenceFile,
    EvidenceRequest, EvidenceResponse, FailureKind, TestFailure,
};

use super::{Evidence, EvidenceStore, MemoryEvidenceStore};

/// Bounded file transfer for a browser or device worker. All paths are virtual;
/// the desktop runner copies reviewed baselines in and retained evidence out.
pub struct RemoteEvidence {
    pub store: Arc<MemoryEvidenceStore>,
    uploaded: usize,
}

impl RemoteEvidence {
    pub fn new() -> Result<Self, TestFailure> {
        let store = Arc::new(MemoryEvidenceStore::new(BTreeMap::new()).map_err(failure)?);
        store
            .create_dir_all(Path::new("/project"))
            .map_err(failure)?;
        store
            .create_dir_all(Path::new("/artifacts"))
            .map_err(failure)?;
        Ok(Self { store, uploaded: 0 })
    }

    pub fn evidence(&self, id: &str, update: bool) -> Result<Evidence, String> {
        Evidence::with_store(
            "/artifacts".into(),
            Path::new("/project"),
            id,
            update,
            self.store.clone(),
        )
    }

    pub fn request(&mut self, request: EvidenceRequest) -> Result<EvidenceResponse, TestFailure> {
        match request {
            EvidenceRequest::Write {
                path,
                offset,
                bytes,
            } => {
                let path = checked(&path)?;
                if !path.starts_with("/project/tests/baselines") {
                    return Err(failure("only project snapshot baselines may be uploaded"));
                }
                if bytes.len() > EVIDENCE_CHUNK_BYTES
                    || self.uploaded.saturating_add(bytes.len()) > EVIDENCE_MAX_TRANSFER_BYTES
                {
                    return Err(failure("evidence upload exceeds its transfer budget"));
                }
                let mut file = if self.store.exists(path) {
                    self.store.read(path).map_err(failure)?
                } else {
                    Vec::new()
                };
                if offset != file.len() as u64
                    || file.len().saturating_add(bytes.len()) > EVIDENCE_MAX_FILE_BYTES
                {
                    return Err(failure("evidence upload is out of order or exceeds 64 MiB"));
                }
                file.extend_from_slice(&bytes);
                self.store
                    .create_dir_all(path.parent().ok_or_else(|| failure("file has no parent"))?)
                    .map_err(failure)?;
                self.store.write(path, &file).map_err(failure)?;
                self.uploaded += bytes.len();
                Ok(EvidenceResponse::Written)
            }
            EvidenceRequest::Read { path, offset } => {
                let file = self.store.read(checked(&path)?).map_err(failure)?;
                let offset = usize::try_from(offset).map_err(failure)?;
                if offset > file.len() {
                    return Err(failure("evidence read offset exceeds file size"));
                }
                let end = file.len().min(offset.saturating_add(EVIDENCE_CHUNK_BYTES));
                Ok(EvidenceResponse::Chunk {
                    bytes: file[offset..end].to_vec(),
                    eof: end == file.len(),
                })
            }
            EvidenceRequest::List => Ok(EvidenceResponse::Files {
                files: self
                    .store
                    .snapshot()
                    .into_iter()
                    .map(|(path, bytes)| EvidenceFile {
                        path: path.to_string_lossy().into_owned(),
                        size: bytes.len() as u64,
                    })
                    .collect(),
            }),
        }
    }
}

fn checked(path: &str) -> Result<&Path, TestFailure> {
    let path = Path::new(path);
    if !path.has_root()
        || path
            .components()
            .any(|part| !matches!(part, Component::RootDir | Component::Normal(_)))
        || !(path.starts_with("/project/tests/baselines") || path.starts_with("/artifacts"))
    {
        return Err(failure("evidence path is outside its virtual roots"));
    }
    Ok(path)
}

fn failure(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error.to_string())
}

#[cfg(test)]
#[path = "../tests/evidence/remote/mod.rs"]
mod tests;
