use super::*;

#[test]
fn retained_workdir_must_be_new_and_absolute() {
    let relative = prepare_workdir(Path::new("/engine"), Some("relative".into())).unwrap_err();
    assert!(relative.contains("absolute path"), "{relative}");
    let existing = tempfile::tempdir().unwrap();
    let error = prepare_workdir(
        Path::new("/engine"),
        Some(existing.path().as_os_str().into()),
    )
    .unwrap_err();
    assert!(error.contains("must name a new path"), "{error}");
}

#[test]
fn configured_engine_root_must_be_an_acacia_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let error = engine_root(dir.path(), None).unwrap_err();
    assert!(error.contains("not an Acacia checkout"), "{error}");
}
