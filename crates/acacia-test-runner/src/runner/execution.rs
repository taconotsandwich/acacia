use super::case::{CaseSetup, run_case};
use super::*;
use crate::plan::{PlayPlans, check_test};
use crate::{TestRunReport, TestRunRequest, TestRuntime, TestSuite, TestTarget, outputs::TestOutputs};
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
        let _span = tracing::info_span!(
            target: "acacia::test_runner",
            "test_run",
            project = %request.project.display(),
        )
        .entered();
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
        event(TestEvent::RunStarted { run_id: run_id.clone() });
        let outcome = (|| {
            validate_run_request(request)?;
            let outputs = TestOutputs::read(&project)?;
            let catalog = outputs
                .contracts
                .as_deref()
                .map(crate::coverage::read_catalog)
                .transpose()?;

            let cargo_only_ids =
                !request.ids.is_empty() && request.ids.iter().all(|id| crate::nextest::is_cargo_test_id(id));
            let run_engine = request.suite.includes_engine() && !(request.suite == TestSuite::All && cargo_only_ids);
            let run_cargo = request.suite.includes_cargo();

            let images = RunImages::new(&project);
            let (engine_image, engine_tests) = if run_engine {
                let image = (self.build)(
                    &project,
                    TestBuildRequest {
                        timeout: self.build_timeout,
                        ..Default::default()
                    },
                    &images,
                    &canceled,
                )?;
                let tests = discover_image(&image, &project, Arc::clone(&canceled), request.gpu_adapter)?;
                (Some(image), tests)
            } else {
                (None, Vec::new())
            };

            let cargo_cases = if run_cargo {
                self.discover_cargo_cases(&project, request.suite, &canceled)?
            } else {
                Vec::new()
            };

            let all_descriptors: Vec<TestDescriptor> = engine_tests
                .iter()
                .cloned()
                .chain(cargo_cases.iter().map(|case| case.descriptor.clone()))
                .collect();
            ensure_unique_identities(&all_descriptors)?;
            for descriptor in &all_descriptors {
                event(TestEvent::Discovered {
                    descriptor: descriptor.clone(),
                });
            }
            let discovered = all_descriptors.len();

            let selected_engine = engine_tests
                .into_iter()
                .filter(|test| request.matches(test))
                .collect::<Vec<_>>();
            let selected_cargo = cargo_cases
                .iter()
                .filter(|case| request.matches(&case.descriptor))
                .collect::<Vec<_>>();

            if selected_engine.is_empty() && selected_cargo.is_empty() {
                return Err(TestFailure::new(
                    FailureKind::Setup,
                    "no project tests matched the selection",
                ));
            }
            for id in &request.ids {
                let found = selected_engine.iter().any(|test| test.id == *id)
                    || selected_cargo.iter().any(|case| case.descriptor.id == *id);
                if !found {
                    return Err(TestFailure::new(
                        FailureKind::Setup,
                        format!("selected test was not discovered: {id}"),
                    ));
                }
            }

            let root = outputs.artifact_root.join(&run_id);
            std::fs::create_dir_all(&root).map_err(infrastructure)?;
            let root = root.canonicalize().map_err(infrastructure)?;

            let mut results = Vec::new();
            let mut editor_image = None;
            let mut player_image = None;
            if let Some(default_image) = engine_image.as_ref() {
                let mut plans = (self.open_plans)(&project, self.build_timeout);
                let checked = selected_engine
                    .into_iter()
                    .map(|mut descriptor| {
                        apply_overrides(&mut descriptor, request);
                        let refusal = check_runnable(&descriptor, request, plans.as_mut()).err();
                        (descriptor, refusal)
                    })
                    .collect::<Vec<_>>();
                for (index, (descriptor, refusal)) in checked.into_iter().enumerate() {
                    if let Some(failure) = refusal {
                        event(TestEvent::Started {
                            id: descriptor.id.clone(),
                        });
                        let mut result = super::case::empty_result(descriptor);
                        result.failures.push(failure);
                        event(TestEvent::Finished { result: result.clone() });
                        results.push(result);
                        continue;
                    }
                    let image = match descriptor.options.host {
                        TestHost::Player => {
                            if player_image.is_none() && !canceled.load(Ordering::Acquire) {
                                player_image = Some((self.build)(
                                    &project,
                                    TestBuildRequest {
                                        host: TestHost::Player,
                                        target: request.target,
                                        runtime: request.runtime,
                                        timeout: self.build_timeout,
                                    },
                                    &images,
                                    &canceled,
                                )?);
                            }
                            player_image.as_ref().unwrap_or(default_image)
                        }
                        TestHost::Editor => {
                            if editor_image.is_none() && !canceled.load(Ordering::Acquire) {
                                editor_image = Some((self.build)(
                                    &project,
                                    TestBuildRequest {
                                        host: TestHost::Editor,
                                        target: TestTarget::Native,
                                        runtime: TestRuntime::Default,
                                        timeout: self.build_timeout,
                                    },
                                    &images,
                                    &canceled,
                                )?);
                            }
                            editor_image.as_ref().unwrap_or(default_image)
                        }
                        TestHost::App => default_image,
                        // The default image's worker refuses a host it does not run.
                        _ => default_image,
                    };
                    let acacia_test::TestOptions { plan, instance, .. } = &descriptor.options;
                    let games = if plan.is_empty() || canceled.load(Ordering::Acquire) {
                        None
                    } else {
                        Some(plans.build(plan, instance, &canceled)?)
                    };
                    event(TestEvent::Started {
                        id: descriptor.id.clone(),
                    });
                    let result = run_case(
                        CaseSetup {
                            image,
                            games: games.as_ref(),
                            plans: plans.as_mut(),
                        },
                        &project,
                        descriptor,
                        &root.join(index.to_string()),
                        Arc::clone(&canceled),
                        request,
                        &mut event,
                    );
                    event(TestEvent::Finished { result: result.clone() });
                    results.push(result);
                }
            }

            if !selected_cargo.is_empty() {
                let cargo_results =
                    self.execute_cargo_cases(&selected_cargo, &root, results.len(), &canceled, &mut event)?;
                results.extend(cargo_results);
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
            crate::write_json(&report, &report.artifact_root.join("results.json")).map_err(infrastructure)?;
            outputs.write_reports(&report).map_err(infrastructure)?;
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

    fn execute_cargo_cases(
        &self,
        selected: &[&crate::nextest::CargoTestCase],
        artifact_root: &Path,
        start_index: usize,
        canceled: &Arc<AtomicBool>,
        event: &mut impl FnMut(TestEvent),
    ) -> Result<Vec<acacia_test::TestResult>, TestFailure> {
        #[cfg(feature = "build")]
        {
            let deadline = TestBuildRequest {
                timeout: self.build_timeout,
                ..Default::default()
            }
            .deadline()?;
            crate::nextest::exec::run_cargo_tests(
                selected,
                self.nextest_override.as_deref(),
                artifact_root,
                start_index,
                deadline,
                canceled,
                event,
            )
        }
        #[cfg(not(feature = "build"))]
        {
            let _ = (selected, artifact_root, start_index, canceled, event);
            Err(TestFailure::new(
                FailureKind::Capability,
                "Cargo script tests require acacia-test-runner built with the `build` feature",
            ))
        }
    }
}

/// Put what the request asks for in place of what the test declares.
fn apply_overrides(descriptor: &mut TestDescriptor, request: &TestRunRequest) {
    if let Some(host) = request.host {
        descriptor.options.host = host;
    } else if request.target != TestTarget::Native || request.runtime != TestRuntime::Default {
        descriptor.options.host = TestHost::Player;
    }
    if let Some(presentation) = request.presentation {
        descriptor.options.presentation = presentation;
    }
    if let Some(adapter) = request.gpu_adapter {
        let options = std::mem::take(&mut descriptor.options);
        descriptor.options = acacia_test::engine::with_test_gpu_adapter(options, Some(adapter));
    }
}

/// Refuse a test that this run cannot execute, before an image or a game is
/// built for it.
fn check_runnable(
    descriptor: &TestDescriptor,
    request: &TestRunRequest,
    plans: &mut dyn PlayPlans,
) -> Result<(), TestFailure> {
    let checked = if request.target == TestTarget::Web && descriptor.language == acacia_test::TestLanguage::Rust {
        Err(TestFailure::new(
            FailureKind::Capability,
            "the Web test host supports managed C# cases; no native Rust test driver is available",
        ))
    } else if descriptor.options.plan.is_empty() {
        Ok(())
    } else {
        check_test(plans, &descriptor.options, request.target)
    };
    checked.map_err(|mut failure| {
        failure.source = Some(descriptor.source.clone());
        failure
    })
}

fn validate_run_request(request: &TestRunRequest) -> Result<(), TestFailure> {
    if request.suite == TestSuite::Cargo
        && (request.host.is_some()
            || request.target != TestTarget::Native
            || request.runtime != TestRuntime::Default
            || request.device.is_some()
            || request.grant_microphone
            || request.presentation.is_some()
            || request.gpu_adapter.is_some())
    {
        return Err(TestFailure::new(
            FailureKind::Capability,
            concat!(
                "Cargo script tests run on the native host via cargo-nextest and do not accept ",
                "engine host, target, runtime, device, presentation, or GPU overrides"
            ),
        ));
    }
    if request.grant_microphone
        && (!matches!(request.target, TestTarget::Android | TestTarget::IosSimulator) || request.device.is_none())
    {
        return Err(TestFailure::new(
            FailureKind::Capability,
            "microphone grants require an explicitly selected Android device or iOS simulator",
        ));
    }
    if matches!(request.target, TestTarget::Native | TestTarget::Web) && request.device.is_some() {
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
    Ok(())
}
