use super::case::run_case;
use super::*;
use crate::{TestRunReport, TestRunRequest, TestRuntime, TestTarget};
use acacia_test::{TestEvent, TestHost};

impl TestRunner {
    pub fn cancel(&self, run_id: &str) -> bool {
        let Ok(active) = self.active.lock() else {
            return false;
        };
        let Some(cancel) = active.get(run_id) else {
            return false;
        };
        cancel.store(true, Ordering::Release);
        true
    }

    pub fn run(
        &self,
        request: &TestRunRequest,
        mut event: impl FnMut(TestEvent),
    ) -> Result<TestRunReport, TestFailure> {
        let project = request.project.canonicalize().map_err(infrastructure)?;
        let run_id = uuid::Uuid::new_v4().to_string();
        let canceled = Arc::new(AtomicBool::new(false));
        self.active
            .lock()
            .map_err(infrastructure)?
            .insert(run_id.clone(), Arc::clone(&canceled));
        let _registration = Registration {
            active: &self.active,
            run_id: &run_id,
        };
        event(TestEvent::RunStarted {
            run_id: run_id.clone(),
        });
        let outcome = (|| {
            if request.grant_microphone
                && (!matches!(
                    request.target,
                    TestTarget::Android | TestTarget::IosSimulator
                ) || request.device.is_none())
            {
                return Err(TestFailure::new(
                    FailureKind::Capability,
                    "microphone grants require an explicitly selected Android device or iOS simulator",
                ));
            }
            let catalog = request
                .contracts
                .as_deref()
                .map(crate::coverage::read_catalog)
                .transpose()?;
            if matches!(request.target, TestTarget::Native | TestTarget::Web)
                && request.device.is_some()
            {
                return Err(TestFailure::new(
                    FailureKind::Capability,
                    "a device selector requires an Android or iOS simulator target",
                ));
            }
            if (request.target != TestTarget::Native || request.runtime != TestRuntime::Default)
                && request.host.is_some_and(|host| host != TestHost::Player)
            {
                return Err(TestFailure::new(
                    FailureKind::Capability,
                    "platform and managed runtime selection require the Player host",
                ));
            }
            let image = (self.build)(
                &project,
                TestBuildRequest {
                    timeout: self.build_timeout,
                    ..Default::default()
                },
                &canceled,
            )?;
            let tests =
                discover_image(&image, &project, Arc::clone(&canceled), request.gpu_adapter)?;
            for descriptor in &tests {
                event(TestEvent::Discovered {
                    descriptor: descriptor.clone(),
                });
            }
            let discovered = tests.len();
            let selected = tests
                .into_iter()
                .filter(|test| request.matches(test))
                .collect::<Vec<_>>();
            if selected.is_empty() {
                return Err(TestFailure::new(
                    FailureKind::Setup,
                    "no project tests matched the selection",
                ));
            }
            for id in &request.ids {
                if !selected.iter().any(|test| test.id == *id) {
                    return Err(TestFailure::new(
                        FailureKind::Setup,
                        format!("selected test was not discovered: {id}"),
                    ));
                }
            }
            let root = request
                .artifact_root
                .clone()
                .unwrap_or_else(|| project.join("caches/test-results"))
                .join(&run_id);
            std::fs::create_dir_all(&root).map_err(infrastructure)?;
            let root = root.canonicalize().map_err(infrastructure)?;
            let mut results = Vec::new();
            let mut player_image = None;
            for (index, mut descriptor) in selected.into_iter().enumerate() {
                if let Some(host) = request.host {
                    descriptor.options.host = host;
                } else if request.target != TestTarget::Native
                    || request.runtime != TestRuntime::Default
                {
                    descriptor.options.host = TestHost::Player;
                }
                if let Some(presentation) = request.presentation {
                    descriptor.options.presentation = presentation;
                }
                if let Some(adapter) = request.gpu_adapter {
                    descriptor.options.gpu_adapter = Some(adapter);
                }
                if request.target == TestTarget::Web
                    && descriptor.language == acacia_test::TestLanguage::Rust
                {
                    event(TestEvent::Started {
                        id: descriptor.id.clone(),
                    });
                    let mut failure = TestFailure::new(
                        FailureKind::Capability,
                        "the Web test host supports managed C# cases; no native Rust test driver is available",
                    );
                    failure.source = Some(descriptor.source.clone());
                    let mut result = super::case::empty_result(descriptor);
                    result.failures.push(failure);
                    event(TestEvent::Finished {
                        result: result.clone(),
                    });
                    results.push(result);
                    continue;
                }
                let image = if descriptor.options.host == TestHost::Player {
                    if player_image.is_none() && !canceled.load(Ordering::Acquire) {
                        player_image = Some((self.build)(
                            &project,
                            TestBuildRequest {
                                host: TestHost::Player,
                                target: request.target,
                                runtime: request.runtime,
                                timeout: self.build_timeout,
                            },
                            &canceled,
                        )?);
                    }
                    player_image.as_ref().unwrap_or(&image)
                } else {
                    &image
                };
                event(TestEvent::Started {
                    id: descriptor.id.clone(),
                });
                let result = run_case(
                    image,
                    &project,
                    descriptor,
                    &root.join(index.to_string()),
                    Arc::clone(&canceled),
                    request,
                    &mut event,
                );
                event(TestEvent::Finished {
                    result: result.clone(),
                });
                results.push(result);
            }
            let mut report = TestRunReport {
                run_id: run_id.clone(),
                discovered,
                results,
                artifact_root: root,
                contract_coverage: None,
            };
            if let Some(catalog) = catalog {
                let coverage = crate::contract_coverage(&report, &catalog)?;
                crate::write_coverage_json(&coverage, &report.artifact_root.join("coverage.json"))
                    .map_err(infrastructure)?;
                report.contract_coverage = Some(coverage);
            }
            crate::write_json(&report, &report.artifact_root.join("results.json"))
                .map_err(infrastructure)?;
            Ok::<_, TestFailure>(report)
        })();
        match &outcome {
            Ok(report) => event(TestEvent::RunFinished {
                run_id: run_id.clone(),
                status: report.status(),
            }),
            Err(failure) => event(TestEvent::RunFailed {
                run_id: run_id.clone(),
                failure: failure.clone(),
            }),
        }
        outcome
    }
}
