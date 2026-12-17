use super::*;

#[test]
fn parse_backend_names_the_backend_or_rejects_the_value() {
    assert_eq!(parse_backend(None), Ok(None));
    assert_eq!(
        parse_backend(Some(OsStr::new("native"))),
        Ok(Some(acacia_core::GraphicsBackendPreference::Native))
    );
    assert_eq!(
        parse_backend(Some(OsStr::new("wgpu"))),
        Ok(Some(acacia_core::GraphicsBackendPreference::Wgpu))
    );
    assert_eq!(
        parse_backend(Some(OsStr::new("Native"))),
        Err(GraphicsBackendOverrideError::InvalidValue {
            value: OsString::from("Native")
        })
    );
}
