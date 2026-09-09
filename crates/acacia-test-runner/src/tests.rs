use crate::TestRunRequest;
use acacia_test::{SourceLocation, TestDescriptor, TestLanguage, TestOptions};

fn descriptor() -> TestDescriptor {
    TestDescriptor {
        id: "movement::jump[fast]".into(),
        name: "Jump fast".into(),
        language: TestLanguage::Rust,
        source: SourceLocation {
            file: "tests/jump.rs".into(),
            line: 12,
        },
        options: TestOptions {
            tags: vec!["smoke".into(), "physics".into()],
            ..Default::default()
        },
        covers: vec!["game.jump".into()],
        parameters: vec![],
    }
}

#[test]
fn selection_combines_identity_substring_and_all_requested_tags() {
    let test = descriptor();
    let mut request = TestRunRequest::new(".");
    assert!(request.matches(&test));
    request.filter = Some("Jump".into());
    request.tags = vec!["smoke".into(), "physics".into()];
    request.ids = vec![test.id.clone()];
    assert!(request.matches(&test));
    request.tags.push("missing".into());
    assert!(!request.matches(&test));
    request.tags.pop();
    request.ids = vec!["different".into()];
    assert!(!request.matches(&test));
}

#[test]
fn platform_and_runtime_selection_survive_serialization_without_changing_case_selection() {
    let test = descriptor();
    let request: TestRunRequest = serde_json::from_value(serde_json::json!({
        "project":"game", "target":"ios-simulator", "runtime":"nativeaot",
        "host":"player", "ids":[test.id], "update_baselines":true
    }))
    .unwrap();
    assert!(request.matches(&test));
    assert_eq!(request.target, crate::TestTarget::IosSimulator);
    assert_eq!(request.runtime, crate::TestRuntime::Nativeaot);
    assert_eq!(request.host, Some(acacia_test::TestHost::Player));
    let encoded = serde_json::to_value(&request).unwrap();
    assert_eq!(encoded["target"], "ios-simulator");
    assert_eq!(encoded["update_baselines"], true);
    assert!("ios-device".parse::<crate::TestTarget>().is_err());
    assert!("mono".parse::<crate::TestRuntime>().is_err());
}
