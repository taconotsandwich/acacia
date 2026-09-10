use acacia_test::{
    FailureKind, ProjectTestWorker, TestFailure, TestSessionRequest, TestSessionResponse,
};

use super::RuntimePlayBackend;

impl ProjectTestWorker for RuntimePlayBackend {
    fn test_session(
        &mut self,
        request: TestSessionRequest,
    ) -> Result<TestSessionResponse, TestFailure> {
        self.dispatch_test(request)
            .map_err(|error| TestFailure::new(FailureKind::Infrastructure, error.to_string()))
    }

    fn shutdown_test_worker(&mut self) -> Result<(), TestFailure> {
        let case = self.test_session.take().map(|session| session.case);
        let result = pollster::block_on(acacia_test_host::shutdown(self, case));
        self.test_offscreen = false;
        self.test_host = None;
        result
    }
}
