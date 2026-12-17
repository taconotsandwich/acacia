use super::*;

#[test]
fn invalid_managed_discovery_is_rejected_before_case_execution() {
    let valid = serde_json::json!({"id":"Cases.Move", "name":"Move", "language":"csharp",
        "source":{"file":"Cases.cs", "line":12}, "options":{"max_frames":60}});
    let parsed = parse_discovery(&serde_json::json!({"tests":[valid.clone()]}).to_string()).unwrap();
    assert_eq!(parsed[0].options.max_frames, 60);
    assert!(matches!(
        parse_discovery(&serde_json::json!({"tests":[valid.clone(), valid.clone()]}).to_string()),
        Err(ManagedTestError::DuplicateIdentity { .. })
    ));
    let mut invalid = valid.clone();
    invalid["options"]["max_frames"] = 0.into();
    assert!(matches!(
        parse_discovery(&serde_json::json!({"tests":[invalid]}).to_string()),
        Err(ManagedTestError::InvalidDescriptor(_))
    ));
    let mut wrong_language = valid;
    wrong_language["language"] = "rust".into();
    assert!(matches!(
        parse_discovery(&serde_json::json!({"tests":[wrong_language]}).to_string()),
        Err(ManagedTestError::NonCsharpTest { .. })
    ));
    assert!(matches!(
        parse_discovery("not-json"),
        Err(ManagedTestError::InvalidDiscovery(_))
    ));
}

struct Backend {
    requests: Vec<serde_json::Value>,
    replies: std::collections::VecDeque<Result<String, HostError>>,
}

impl Host for Backend {
    fn capture_frame(&mut self) -> crate::CaptureFuture<'_> {
        Box::pin(async {
            Err(acacia_test::TestFailure::new(
                acacia_test::FailureKind::Capability,
                "fixture has no rendering",
            ))
        })
    }
    fn execute_ui(
        &mut self,
        _: &std::collections::BTreeMap<String, acacia_script_host::reference::NodeRef>,
        _: &acacia_test::UITestTarget,
        _: acacia_test::UITestAction,
    ) -> Result<(), acacia_test::TestFailure> {
        Err(acacia_test::TestFailure::new(
            acacia_test::FailureKind::Capability,
            "fixture has no UI",
        ))
    }
    fn queue_input(&mut self, _: &TestCommand) -> Result<(), acacia_test::TestFailure> {
        Err(acacia_test::TestFailure::new(
            acacia_test::FailureKind::Capability,
            "fixture has no input",
        ))
    }
    fn step(&mut self) -> Result<(), HostError> {
        panic!("protocol transport cannot advance the host")
    }
    fn clock(&self) -> (u64, u64) {
        (0, 0)
    }
    fn shutdown(&mut self) -> Result<(), HostError> {
        panic!("protocol transport cannot destroy the host")
    }
    fn is_active(&self) -> bool {
        true
    }
    fn capture_logs(&mut self) {}
    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, HostError> {
        self.requests.push(request);
        self.replies.pop_front().unwrap()
    }
}

#[test]
fn managed_session_preserves_commands_clocks_and_cleanup_errors() {
    let mut backend = Backend {
        requests: Vec::new(),
        replies: [
            Ok(r#"{"status":"running","commands":[{"op":"observe","name":"score","value":42}]}"#.into()),
            Ok(r#"{"status":"passed"}"#.into()),
            Err(HostError::managed_dispatch(std::io::Error::other(
                "managed cleanup dispatcher failed",
            ))),
        ]
        .into(),
    };
    let progress = start(
        &mut backend,
        "Cases.Move",
        &BTreeMap::new(),
        Path::new("/artifacts"),
        None,
    )
    .unwrap();
    assert_eq!(progress.status, TestStatus::Running);
    assert!(matches!(&progress.commands[0], TestCommand::Observe { name, value } if name == "score" && value == 42));
    let completed = poll(&mut backend, 4, 2).unwrap();
    assert_eq!((completed.frames, completed.fixed_ticks), (4, 2));
    assert_eq!(completed.status, TestStatus::Passed);
    assert_eq!(backend.requests[1]["fixed_tick"], 2);
    assert!(matches!(
        cancel(&mut backend, 4, 2),
        Err(ManagedTestError::Host(HostError::ManagedDispatch(ref source))) if source.is::<std::io::Error>()
    ));
    assert_eq!(backend.requests[2]["op"], "cancel");
}
