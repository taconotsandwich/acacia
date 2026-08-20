
use super::*;

#[test]
fn registered_cases_are_the_exact_measurement_inventory() {
    assert_eq!(
        registered_cases(),
        [
            "build.bundle-size.metal-2d-rust-z.total-bytes",
            "build.bundle-size.metal-2d-rust-z.exe-bytes",
            "build.bundle-size.metal-2d-rust-z.shader-library-bytes",
            "build.bundle-size.metal-2d-rust-z.shader-variants",
        ]
    );
    validate_cases("bundle-size", &registered_cases()).unwrap();
}

#[test]
fn validate_cases_rejects_registry_drift() {
    let mut reordered = registered_cases();
    reordered.swap(0, 1);
    let error = validate_cases("bundle-size", &reordered).unwrap_err();
    assert!(
        error.contains("do not match the bundle-size runner"),
        "{error}"
    );
    assert!(validate_cases("bundle-size", &[]).is_err());
}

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
