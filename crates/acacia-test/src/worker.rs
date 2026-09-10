use serde::{Deserialize, Serialize};

use crate::{TestFailure, TestSessionRequest, TestSessionResponse};

pub trait ProjectTestWorker {
    fn test_session(
        &mut self,
        request: TestSessionRequest,
    ) -> Result<TestSessionResponse, TestFailure>;
    fn shutdown_test_worker(&mut self) -> Result<(), TestFailure>;
    fn evidence(&mut self, _: EvidenceRequest) -> Result<EvidenceResponse, TestFailure> {
        Err(TestFailure::new(
            crate::FailureKind::Capability,
            "this worker uses local evidence files",
        ))
    }
}

pub const EVIDENCE_CHUNK_BYTES: usize = 512 * 1024;
pub const EVIDENCE_MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
pub const EVIDENCE_MAX_TRANSFER_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
pub enum EvidenceRequest {
    Write {
        path: String,
        offset: u64,
        bytes: Vec<u8>,
    },
    Read {
        path: String,
        offset: u64,
    },
    List,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct EvidenceFile {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum EvidenceResponse {
    Written,
    Chunk { bytes: Vec<u8>, eof: bool },
    Files { files: Vec<EvidenceFile> },
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WorkerRequestEnvelope {
    pub id: u64,
    pub request: WorkerRequest,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum WorkerRequest {
    Session(TestSessionRequest),
    Evidence(EvidenceRequest),
    Shutdown,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WorkerResponseEnvelope {
    pub id: Option<u64>,
    pub response: WorkerResponse,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum WorkerResponse {
    Session(Result<TestSessionResponse, TestFailure>),
    Evidence(Result<EvidenceResponse, TestFailure>),
    Stopped(Result<(), TestFailure>),
    Invalid(String),
}
