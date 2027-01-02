use std::{cell::RefCell, rc::Rc};

use acacia_runtime::{TestAppMode, TestAppOptions};
use acacia_test::{
    FailureKind, TestFailure, TestHost, TestLanguage, TestOptions, TestPresentation, TestSessionRequest,
    TestSessionResponse, WorkerRequest, WorkerRequestEnvelope, WorkerResponse, WorkerResponseEnvelope,
};
use wasm_bindgen::prelude::*;

use crate::{TestSession, evidence::RemoteEvidence, runtime_host};

#[wasm_bindgen]
unsafe extern "C" {
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaTestPanic)]
    fn report_browser_panic(message: &str);
}

/// One browser document owns one managed runtime and one test case. The desktop
/// adapter opens a fresh document for discovery and each selected case.
#[wasm_bindgen]
pub struct WebTestWorker {
    state: Rc<RefCell<Option<WebWorker>>>,
}

#[wasm_bindgen]
impl WebTestWorker {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas_id: String, data_url: String, scripts_url: String) -> Result<Self, JsValue> {
        // Wasm panics abort their future, so the bridge must retire the pending
        // request directly instead of waiting for that future to resolve.
        std::panic::set_hook(Box::new(|info| report_browser_panic(&info.to_string())));
        Ok(Self {
            state: Rc::new(RefCell::new(Some(WebWorker {
                canvas_id,
                data_url,
                scripts_url,
                host: Default::default(),
                session: None,
                surface: None,
                evidence: RemoteEvidence::new().map_err(js_error)?,
                booted: false,
            }))),
        })
    }

    pub async fn exchange(&self, request: String) -> Result<String, JsValue> {
        if request.len() > 16 * 1024 * 1024 {
            return Err(JsValue::from_str("test request exceeds 16 MiB"));
        }
        // Taking ownership across await rejects reentrant calls without holding
        // a RefCell borrow while browser fetch/GPU promises are pending.
        let mut worker = self
            .state
            .borrow_mut()
            .take()
            .ok_or_else(|| JsValue::from_str("browser test request is already pending"))?;
        let response = match serde_json::from_str::<WorkerRequestEnvelope>(&request) {
            Ok(WorkerRequestEnvelope { id, request }) => {
                let response = match request {
                    WorkerRequest::Session(request) => WorkerResponse::Session(worker.session(request).await),
                    WorkerRequest::Evidence(request) => WorkerResponse::Evidence(if worker.session.is_some() {
                        Err(setup("evidence transfer requires an idle case"))
                    } else {
                        worker.evidence.request(request)
                    }),
                    WorkerRequest::Shutdown => WorkerResponse::Stopped(worker.shutdown().await),
                };
                WorkerResponseEnvelope { id: Some(id), response }
            }
            Err(error) => WorkerResponseEnvelope {
                id: None,
                response: WorkerResponse::Invalid(error.to_string()),
            },
        };
        *self.state.borrow_mut() = Some(worker);
        serde_json::to_string(&response).map_err(js_error)
    }
}

struct WebWorker {
    canvas_id: String,
    data_url: String,
    scripts_url: String,
    host: runtime_host::ApplicationHost,
    session: Option<TestSession>,
    surface: Option<acacia_gpu::surface::Surface>,
    evidence: RemoteEvidence,
    booted: bool,
}

impl WebWorker {
    async fn session(&mut self, request: TestSessionRequest) -> Result<TestSessionResponse, TestFailure> {
        match request {
            TestSessionRequest::Discover { gpu_adapter, .. } => {
                if gpu_adapter.is_some() {
                    return Err(capability("browser tests cannot enforce a GPU adapter class"));
                }
                self.claim_boot()?;
                let mut tests = Vec::new();
                let mut runtime = acacia_runtime::build_web_test_app(
                    &self.canvas_id,
                    &self.data_url,
                    &self.scripts_url,
                    TestAppOptions {
                        mode: TestAppMode::Discover,
                        software_adapter: None,
                        user_root: "/discovery".into(),
                    },
                    |app, _| {
                        tests = runtime_host::fixtures::managed_tests(&mut app.world)?;
                        Ok(())
                    },
                )
                .await
                .map_err(|error| runtime_host::fixtures::boot_failure(error, None))?;
                runtime
                    .app
                    .shutdown()
                    .map_err(|error| TestFailure::new(FailureKind::Teardown, error.to_string()))?;
                Ok(TestSessionResponse::Discovered { tests })
            }
            TestSessionRequest::Start {
                id,
                options,
                user_root,
                update_baselines,
                ..
            } => {
                self.claim_boot()?;
                let result = self.start(&id, *options, user_root, update_baselines).await;
                match result {
                    Ok(response) => Ok(response),
                    Err(failure) => {
                        if let Err(mut cleanup) = self.shutdown().await {
                            cleanup.message = format!("{failure}; cleanup: {}", cleanup.message);
                            return Err(cleanup);
                        }
                        Ok(TestSessionResponse::Rejected { failure })
                    }
                }
            }
            TestSessionRequest::Advance => {
                let session = self.session.as_mut().ok_or_else(|| setup("no active browser test"))?;
                Ok(TestSessionResponse::Progress {
                    state: session.advance(&mut self.host).await,
                })
            }
            TestSessionRequest::AdvanceInstances { events, paused_ms } => {
                let session = self.session.as_mut().ok_or_else(|| setup("no active browser test"))?;
                let paused = std::time::Duration::from_millis(paused_ms);
                Ok(TestSessionResponse::Progress {
                    state: session.advance_instances(&mut self.host, events, paused).await,
                })
            }
            TestSessionRequest::Finish { cancel } => {
                let session = self.session.take().ok_or_else(|| setup("no active browser test"))?;
                let result = session.finish(&mut self.host, cancel).await;
                self.surface = None;
                Ok(TestSessionResponse::Finished {
                    result: Box::new(result),
                })
            }
        }
    }

    async fn start(
        &mut self,
        id: &str,
        options: TestOptions,
        user_root: std::path::PathBuf,
        update: bool,
    ) -> Result<TestSessionResponse, TestFailure> {
        acacia_test::engine::validate_test_options(&options).map_err(setup)?;
        if acacia_test::engine::test_gpu_adapter(&options).is_some() {
            return Err(capability("browser tests cannot enforce a GPU adapter class"));
        }
        if options.host != TestHost::Player || options.presentation == TestPresentation::Windowed {
            return Err(capability(
                "browser worker requires Player with Headless or Offscreen presentation",
            ));
        }
        let evidence = self.evidence.evidence(id, update).map_err(setup)?;
        let clock = acacia_app::ControlledClock {
            frame_delta: options.frame_delta,
            fixed_delta: options.fixed_delta,
        };
        let mut descriptor = None;
        let mut aliases = Default::default();
        let mut rejected = None;
        let managed_logs = runtime_host::fixtures::collect_managed_logs();
        let runtime = acacia_runtime::build_web_test_app(
            &self.canvas_id,
            &self.data_url,
            &self.scripts_url,
            TestAppOptions {
                mode: TestAppMode::Run,
                software_adapter: None,
                user_root,
            },
            |app, info| {
                evidence.install(app);
                app.world.insert_resource(managed_logs);
                let tests = runtime_host::fixtures::managed_tests(&mut app.world)?;
                if let Err(failure) = runtime_host::fixtures::preflight(
                    info,
                    &options,
                    runtime_host::fixtures::managed_host_loaded(&app.world),
                ) {
                    let message = failure.to_string();
                    rejected = Some(failure);
                    return Err(message.into());
                }
                let mut selected = tests
                    .into_iter()
                    .find(|case| case.id == id)
                    .ok_or_else(|| format!("unknown browser test: {id}"))?;
                if selected.language != TestLanguage::Csharp {
                    return Err("browser test host does not support native script registration".into());
                }
                selected.options = options.clone();
                descriptor = Some(selected);
                aliases = runtime_host::fixtures::aliases(&app.world);
                acacia_runtime::apply_controlled_clock(app, clock).map_err(|error| error.to_string())?;
                Ok(())
            },
        )
        .await
        .map_err(|error| runtime_host::fixtures::boot_failure(error, rejected))?;
        let (app, surface) = runtime.into_parts();
        self.surface = Some(surface);
        self.host = runtime_host::ApplicationHost::new(app, clock, options.presentation)?;
        let session = TestSession::new(
            descriptor.ok_or_else(|| setup("browser boot omitted the test"))?,
            evidence,
            aliases,
        );
        self.session = Some(session);
        let session = self.session.as_mut().expect("test session was just installed");
        session.start_managed(&mut self.host, None).await?;
        let state = session.progress();
        Ok(TestSessionResponse::Progress { state })
    }

    fn claim_boot(&mut self) -> Result<(), TestFailure> {
        if self.booted {
            return Err(setup("open a fresh browser document for each test or discovery"));
        }
        self.booted = true;
        Ok(())
    }

    async fn shutdown(&mut self) -> Result<(), TestFailure> {
        let result = crate::shutdown(&mut self.host, self.session.take()).await;
        self.surface = None;
        result
    }
}

fn setup(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Setup, error.to_string())
}
fn capability(message: impl Into<String>) -> TestFailure {
    TestFailure::new(FailureKind::Capability, message)
}
fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}
