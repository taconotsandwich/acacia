use super::*;
#[test]
fn discovery_moves_with_the_project_and_removes_retired_records() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let mut registration = Registration {
        record: json!({"session":"fixture","mode":"live"}),
        path: None,
    };
    registration.update(Some(first.path().into())).unwrap();
    let first_path = registration.path.clone().unwrap();
    assert!(first_path.exists());
    registration.update(Some(second.path().into())).unwrap();
    let second_path = registration.path.clone().unwrap();
    assert!(!first_path.exists());
    let record: Value = serde_json::from_slice(&std::fs::read(&second_path).unwrap()).unwrap();
    assert_eq!(record["project"], json!(second.path()));
    registration.update(None).unwrap();
    assert!(!second_path.exists());
}
