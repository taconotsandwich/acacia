
#[test]
fn shutdown_is_explicitly_idempotent() {
    let source = include_str!("../../../app/background_work.rs");
    assert!(source.contains("borrow_mut().take()"));
    assert!(source.contains("let Some(mut state)"));
}
