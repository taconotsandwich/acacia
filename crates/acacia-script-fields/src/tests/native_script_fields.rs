use alloc::string::ToString;

use super::*;

#[test]
fn capture_error_preserves_access_source() {
    let error = NativeScriptReadError::from(ScriptFieldAccessError::Fault);
    assert_eq!(error, NativeScriptReadError::Capture(ScriptFieldAccessError::Fault));
    assert_eq!(
        error.to_string(),
        "native field capture failed: native script field access faulted"
    );
    let source = core::error::Error::source(&error).expect("capture error has a source");
    assert_eq!(
        source.downcast_ref::<ScriptFieldAccessError>(),
        Some(&ScriptFieldAccessError::Fault)
    );
    assert!(core::error::Error::source(&NativeScriptReadError::MissingCapture).is_none());
}
