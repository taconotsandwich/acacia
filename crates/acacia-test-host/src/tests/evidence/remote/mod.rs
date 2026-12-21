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
    for (path, bytes) in files.into_iter().filter(|(path, _)| path.starts_with("/project")) {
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
    assert_eq!(acacia_test::engine::failure_expected(&failures[0]), Some(&10.into()));
    assert_eq!(acacia_test::engine::failure_actual(&failures[0]), Some(&9.into()));
    assert!(next.store.exists(Path::new("/artifacts/snapshots/health.diff.json")));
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
    let EvidenceResponse::Files { files } = remote.request(EvidenceRequest::List).unwrap() else {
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

#[test]
fn transfer_allows_exact_budget_and_rejects_one_byte_over() {
    let mut remote = RemoteEvidence::new().unwrap();
    remote.uploaded = EVIDENCE_MAX_TRANSFER_BYTES - 1;
    let path = "/project/tests/baselines/case/boundary.bin";
    assert!(matches!(
        remote.request(EvidenceRequest::Write {
            path: path.into(),
            offset: 0,
            bytes: vec![7],
        }),
        Ok(EvidenceResponse::Written)
    ));
    let error = remote
        .request(EvidenceRequest::Write {
            path: path.into(),
            offset: 1,
            bytes: vec![8],
        })
        .unwrap_err();
    assert!(error.message.contains("transfer budget"), "{error}");
}

#[test]
fn read_at_exact_file_end_returns_empty_eof_chunk_and_past_end_fails() {
    let mut remote = RemoteEvidence::new().unwrap();
    let path = "/project/tests/baselines/case/exact.bin";
    remote
        .request(EvidenceRequest::Write {
            path: path.into(),
            offset: 0,
            bytes: vec![1, 2, 3],
        })
        .unwrap();

    let response = remote
        .request(EvidenceRequest::Read {
            path: path.into(),
            offset: 3,
        })
        .unwrap();
    assert!(matches!(
        response,
        EvidenceResponse::Chunk { ref bytes, eof: true } if bytes.is_empty()
    ));

    let error = remote
        .request(EvidenceRequest::Read {
            path: path.into(),
            offset: 4,
        })
        .unwrap_err();
    assert!(error.message.contains("exceeds file size"), "{error}");
}
