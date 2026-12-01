use super::*;
#[test]
fn discovery_moves_with_the_project_and_removes_retired_records() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let mut registration = Registration {
        record: SessionRegistration {
            session: "fixture".into(),
            mode: "live".into(),
            pid: None,
            project: None,
            socket: None,
        },
        path: None,
    };
    registration.update(Some(first.path().into())).unwrap();
    let first_path = registration.path.clone().unwrap();
    assert!(first_path.exists());
    registration.update(Some(second.path().into())).unwrap();
    let second_path = registration.path.clone().unwrap();
    assert!(!first_path.exists());
    let record: SessionRegistration = serde_json::from_slice(&std::fs::read(&second_path).unwrap()).unwrap();
    assert_eq!(record.project.as_deref(), Some(second.path()));
    registration.update(None).unwrap();
    assert!(!second_path.exists());
}
