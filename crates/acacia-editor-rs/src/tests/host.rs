use super::{EditorImageError, require_abi};
use crate::native::ABI_VERSION;

#[test]
fn an_image_of_another_abi_version_is_refused() {
    assert!(require_abi(ABI_VERSION).is_ok());
    let unsupported = ABI_VERSION + 1;
    assert!(matches!(
        require_abi(unsupported),
        Err(EditorImageError::UnsupportedAbi {
            actual,
            expected: ABI_VERSION,
        }) if actual == unsupported
    ));
}
