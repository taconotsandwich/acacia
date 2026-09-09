use std::{
    collections::BTreeMap,
    path::{Component, Path},
    sync::Arc,
};

use acacia_test::{
    EvidenceFile, EvidenceRequest, EvidenceResponse, FailureKind, TestFailure, EVIDENCE_CHUNK_BYTES,
};

use super::{Evidence, EvidenceStore, MemoryEvidenceStore};

const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
const MAX_UPLOAD_BYTES: usize = 256 * 1024 * 1024;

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
                    || self.uploaded.saturating_add(bytes.len()) > MAX_UPLOAD_BYTES
                {
                    return Err(failure("evidence upload exceeds its transfer budget"));
                }
                let mut file = if self.store.exists(path) {
                    self.store.read(path).map_err(failure)?
                } else {
                    Vec::new()
                };
                if offset != file.len() as u64
                    || file.len().saturating_add(bytes.len()) > MAX_FILE_BYTES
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
    if !path.is_absolute()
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
mod tests {
    use super::*;
    use acacia_test::{SnapshotTolerance, TestCommand};

    #[test]
    fn transferred_baselines_use_the_same_comparator_and_retain_real_artifact_bytes() {
        let remote = RemoteEvidence::new().unwrap();
        let mut first = remote.evidence("case", true).unwrap();
        first
            .accept(
                TestCommand::MatchSnapshot {
                    name: "health".into(),
                    value: 10.into(),
                    tolerance: SnapshotTolerance::default(),
                    source: None,
                },
                1,
                0,
            )
            .unwrap();
        assert!(first.validate().is_empty());
        let files = remote.store.snapshot();
        let mut next = RemoteEvidence::new().unwrap();
        for (path, bytes) in files
            .into_iter()
            .filter(|(path, _)| path.starts_with("/project"))
        {
            next.request(EvidenceRequest::Write {
                path: path.to_string_lossy().into_owned(),
                offset: 0,
                bytes,
            })
            .unwrap();
        }
        let mut actual = next.evidence("case", false).unwrap();
        actual
            .accept(
                TestCommand::MatchSnapshot {
                    name: "health".into(),
                    value: 9.into(),
                    tolerance: SnapshotTolerance::default(),
                    source: None,
                },
                2,
                1,
            )
            .unwrap();
        let failures = actual.validate();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, FailureKind::Assertion);
        assert_eq!(failures[0].expected, Some(10.into()));
        assert_eq!(failures[0].actual, Some(9.into()));
        assert!(next
            .store
            .exists(Path::new("/artifacts/snapshots/health.diff.json")));
        let EvidenceResponse::Chunk { bytes, eof } = next
            .request(EvidenceRequest::Read {
                path: "/artifacts/snapshots/health.actual.json".into(),
                offset: 0,
            })
            .unwrap()
        else {
            panic!("missing artifact chunk");
        };
        assert!(eof);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            serde_json::json!(9)
        );
    }

    #[test]
    fn transfer_rejects_traversal_out_of_order_and_oversized_chunks() {
        let mut remote = RemoteEvidence::new().unwrap();
        for request in [
            EvidenceRequest::Write {
                path: "/project/tests/baselines/../escaped".into(),
                offset: 0,
                bytes: vec![1],
            },
            EvidenceRequest::Write {
                path: "/artifacts/injected".into(),
                offset: 0,
                bytes: vec![1],
            },
            EvidenceRequest::Write {
                path: "/project/tests/baselines/case/state".into(),
                offset: 3,
                bytes: vec![1],
            },
            EvidenceRequest::Write {
                path: "/project/tests/baselines/case/state".into(),
                offset: 0,
                bytes: vec![1; EVIDENCE_CHUNK_BYTES + 1],
            },
        ] {
            assert!(remote.request(request).is_err());
        }
        assert!(remote.store.snapshot().is_empty());
    }

    #[test]
    fn ordered_chunks_roundtrip_across_the_transfer_boundary() {
        let mut remote = RemoteEvidence::new().unwrap();
        let path = "/project/tests/baselines/case/large.json";
        let bytes = vec![42; EVIDENCE_CHUNK_BYTES + 17];
        for (index, chunk) in bytes.chunks(EVIDENCE_CHUNK_BYTES).enumerate() {
            remote
                .request(EvidenceRequest::Write {
                    path: path.into(),
                    offset: (index * EVIDENCE_CHUNK_BYTES) as u64,
                    bytes: chunk.to_vec(),
                })
                .unwrap();
        }
        let EvidenceResponse::Files { files } = remote.request(EvidenceRequest::List).unwrap()
        else {
            panic!("missing manifest");
        };
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].size, bytes.len() as u64);
        let mut actual = Vec::new();
        loop {
            let EvidenceResponse::Chunk { bytes, eof } = remote
                .request(EvidenceRequest::Read {
                    path: path.into(),
                    offset: actual.len() as u64,
                })
                .unwrap()
            else {
                panic!("missing chunk");
            };
            assert!(bytes.len() <= EVIDENCE_CHUNK_BYTES);
            actual.extend(bytes);
            if eof {
                break;
            }
        }
        assert_eq!(actual, bytes);
    }
}
