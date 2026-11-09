use super::require_abi;

#[test]
fn an_image_of_another_abi_version_is_refused() {
    assert_eq!(require_abi(1), Ok(()));
    assert_eq!(
        require_abi(u32::MAX),
        Err(format!(
            "Rust editor image ABI: unsupported version {}; expected 1",
            u32::MAX
        ))
    );
}
