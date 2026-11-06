use super::*;
use acacia_test::{EvidenceFile, TestStatus};

fn result() -> TestResult {
    TestResult {
        descriptor: crate::tests::descriptor(),
        status: TestStatus::Passed,
        frames: 1,
        fixed_ticks: 0,
        elapsed_ms: 1,
        failures: vec![],
        observations: vec![],
        artifacts: vec!["/artifacts/state.json".into()],
        logs: vec![],
    }
}

#[test]
fn baseline_upload_is_chunked_and_empty_files_still_require_acknowledgement() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().join("tests/baselines/case");
    fs::create_dir_all(&root).unwrap();
    let bytes = vec![42; EVIDENCE_CHUNK_BYTES + 7];
    fs::write(root.join("state.json"), &bytes).unwrap();
    let mut uploaded = Vec::new();
    upload_baselines(project.path(), &mut |request| {
        let EvidenceRequest::Write {
            path,
            offset,
            bytes,
        } = request
        else {
            panic!()
        };
        assert_eq!(path, "/project/tests/baselines/case/state.json");
        assert_eq!(offset, uploaded.len() as u64);
        assert!(bytes.len() <= EVIDENCE_CHUNK_BYTES);
        uploaded.extend(bytes);
        Ok(EvidenceResponse::Written)
    })
    .unwrap();
    assert_eq!(uploaded, bytes);
    fs::write(root.join("state.json"), []).unwrap();
    let failure = upload_baselines(project.path(), &mut |request| {
        let EvidenceRequest::Write { bytes, .. } = request else {
            panic!()
        };
        assert!(bytes.is_empty());
        Ok(EvidenceResponse::Files { files: vec![] })
    })
    .unwrap_err();
    assert!(failure.contains("acknowledge"));
}

#[test]
fn oversized_sparse_baseline_is_rejected_before_reading_or_transmitting() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().join("tests/baselines");
    fs::create_dir_all(&root).unwrap();
    File::create(root.join("large.png"))
        .unwrap()
        .set_len(EVIDENCE_MAX_FILE_BYTES as u64 + 1)
        .unwrap();
    let failure = upload_baselines(project.path(), &mut |_| {
        panic!("oversized file transmitted")
    })
    .unwrap_err();
    assert!(failure.contains("64 MiB"));
}

#[test]
fn downloaded_artifacts_keep_exact_bytes_and_baselines_need_explicit_updates() {
    let project = tempfile::tempdir().unwrap();
    let artifacts = tempfile::tempdir().unwrap();
    for update in [false, true] {
        let mut result = result();
        retain_evidence(
            project.path(),
            artifacts.path(),
            update,
            &mut result,
            &mut |request| {
                Ok(match request {
                    EvidenceRequest::List => EvidenceResponse::Files {
                        files: vec![
                            EvidenceFile {
                                path: "/artifacts/state.json".into(),
                                size: 2,
                            },
                            EvidenceFile {
                                path: "/project/tests/baselines/case/state.json".into(),
                                size: 2,
                            },
                        ],
                    },
                    EvidenceRequest::Read { offset, .. } => {
                        assert!(offset < 2);
                        EvidenceResponse::Chunk {
                            bytes: vec![b"42"[offset as usize]],
                            eof: offset == 1,
                        }
                    }
                    _ => panic!(),
                })
            },
        )
        .unwrap();
        assert_eq!(fs::read(&result.artifacts[0]).unwrap(), b"42");
        assert_eq!(
            project
                .path()
                .join("tests/baselines/case/state.json")
                .exists(),
            update
        );
    }
}

#[test]
fn invalid_manifest_and_chunks_cannot_escape_or_claim_missing_artifacts() {
    let project = tempfile::tempdir().unwrap();
    let artifacts = tempfile::tempdir().unwrap();
    for path in ["/artifacts/../escaped", "/elsewhere/state.json"] {
        let failure = retain_evidence(
            project.path(),
            artifacts.path(),
            false,
            &mut result(),
            &mut |_| {
                Ok(EvidenceResponse::Files {
                    files: vec![EvidenceFile {
                        path: path.into(),
                        size: 1,
                    }],
                })
            },
        );
        assert!(failure.is_err());
    }
    for chunk in [vec![], vec![1, 2, 3]] {
        let failure = retain_evidence(
            project.path(),
            artifacts.path(),
            false,
            &mut result(),
            &mut |request| {
                Ok(match request {
                    EvidenceRequest::List => EvidenceResponse::Files {
                        files: vec![EvidenceFile {
                            path: "/artifacts/state.json".into(),
                            size: 2,
                        }],
                    },
                    _ => EvidenceResponse::Chunk {
                        bytes: chunk.clone(),
                        eof: false,
                    },
                })
            },
        );
        assert!(failure.is_err());
        assert!(!artifacts.path().join("state.json").exists());
    }
    assert!(
        retain_evidence(
            project.path(),
            artifacts.path(),
            false,
            &mut result(),
            &mut |_| { Ok(EvidenceResponse::Files { files: vec![] }) }
        )
        .unwrap_err()
        .contains("omitted a declared artifact")
    );
}

#[cfg(unix)]
#[test]
fn symbolic_link_parents_cannot_redirect_uploads_or_downloads() {
    let project = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir_all(outside.path().join("baselines")).unwrap();
    std::os::unix::fs::symlink(outside.path(), project.path().join("tests")).unwrap();
    assert!(
        upload_baselines(project.path(), &mut |_| panic!(
            "outside baseline transmitted"
        ))
        .is_err()
    );
    let artifacts = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), artifacts.path().join("redirect")).unwrap();
    assert!(destination(artifacts.path(), Path::new("redirect/state.json")).is_err());
    assert!(!outside.path().join("state.json").exists());
}
