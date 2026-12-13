use acacia_test::{FailureKind, ProjectTestWorker, TestFailure, TestSessionRequest, TestSessionResponse};

use super::{RuntimePlayBackend, TestSession};

impl ProjectTestWorker for RuntimePlayBackend {
    fn test_session(&mut self, request: TestSessionRequest) -> Result<TestSessionResponse, TestFailure> {
        self.dispatch_test(request)
            .map_err(|error| TestFailure::new(FailureKind::Infrastructure, error.to_string()))
    }

    fn shutdown_test_worker(&mut self) -> Result<(), TestFailure> {
        #[cfg(feature = "editor-project-tests")]
        let (case, editor_host) = match self.test_session.take() {
            Some(TestSession { case, _editor_host }) => (Some(case), _editor_host),
            None => (None, None),
        };
        #[cfg(not(feature = "editor-project-tests"))]
        let case = self.test_session.take().map(|TestSession { case }| case);
        let result = pollster::block_on(acacia_test_host::shutdown(self, case));
        self.test_offscreen = false;
        self.test_host = None;
        self.test_gpu_adapter = None;
        #[cfg(feature = "editor-project-tests")]
        {
            self.test_editor_viewport = None;
            // Managed async cleanup continues using this authoring session.
            drop(editor_host);
        }
        result
    }
}
