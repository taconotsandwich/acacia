use super::*;

#[test]
fn a_backend_with_no_session_has_no_imports_to_refresh() {
    let mut backend = RuntimePlayBackend::new(&[]);
    assert!(matches!(backend.refresh_imports(), Err(PlayError::NotActive)));
}

#[test]
fn a_backend_with_no_session_has_no_failed_loads_to_take() {
    let mut backend = RuntimePlayBackend::new(&[]);
    assert!(matches!(backend.take_failed_loads(), Err(PlayError::NotActive)));
}
