use serde::{Deserialize, Serialize};

use crate::{TestFailure, TestSessionRequest, TestSessionResponse};

pub trait ProjectTestWorker {
    fn test_session(
        &mut self,
        request: TestSessionRequest,
    ) -> Result<TestSessionResponse, TestFailure>;
    fn shutdown_test_worker(&mut self) -> Result<(), TestFailure>;
}

#[derive(Debug, Deserialize, Serialize)]
pub struct WorkerRequestEnvelope {
    pub id: u64,
    pub request: WorkerRequest,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum WorkerRequest {
    Session(TestSessionRequest),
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
    Stopped(Result<(), TestFailure>),
    Invalid(String),
}
