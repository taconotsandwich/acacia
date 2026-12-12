use super::require_abi;
use crate::native::ABI_VERSION;

#[test]
fn an_image_of_another_abi_version_is_refused() {
    assert_eq!(require_abi(ABI_VERSION), Ok(()));
    let unsupported = ABI_VERSION + 1;
    assert_eq!(
        require_abi(unsupported),
        Err(format!(
            "Rust editor image ABI: unsupported version {unsupported}; expected {ABI_VERSION}"
        ))
    );
}
