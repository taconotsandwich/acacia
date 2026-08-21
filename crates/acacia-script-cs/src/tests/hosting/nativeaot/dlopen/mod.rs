use super::*;

#[test]
#[cfg(feature = "dotnet")]
fn nativeaot_load_nonexistent_returns_err() {
    use std::path::Path;
    let result = NativeAotRuntime::load(Path::new("/nonexistent/does_not_exist.dylib"));
    assert!(result.is_err());
}
