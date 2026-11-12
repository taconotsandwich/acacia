use super::*;
use core::mem;

#[test]
fn status_code_size() {
    assert_eq!(mem::size_of::<StatusCode>(), 4);
}

#[test]
fn status_code_discriminants() {
    assert_eq!(StatusCode::Ok as u32, 0);
    assert_eq!(StatusCode::EntityDead as u32, 1);
    assert_eq!(StatusCode::ComponentNotFound as u32, 2);
    assert_eq!(StatusCode::ScriptNotFound as u32, 3);
    assert_eq!(StatusCode::InvalidArgument as u32, 4);
    assert_eq!(StatusCode::InternalError as u32, 5);
    assert_eq!(StatusCode::AlreadyExists as u32, 6);
    assert_eq!(StatusCode::MissingRequiredComponent as u32, 7);
    assert_eq!(StatusCode::PoolFull as u32, 8);
    assert_eq!(StatusCode::InvalidHandle as u32, 9);
    assert_eq!(StatusCode::DimensionMismatch as u32, 10);
    assert_eq!(StatusCode::ReferenceNotFound as u32, 11);
    assert_eq!(StatusCode::ReferenceOwnerMismatch as u32, 12);
    assert_eq!(StatusCode::ReferenceContractMismatch as u32, 13);
    assert_eq!(StatusCode::ReferenceTypeMismatch as u32, 14);
    assert_eq!(StatusCode::ReferenceLayoutMismatch as u32, 15);
    assert_eq!(StatusCode::NotReady as u32, 16);
    assert_eq!(StatusCode::Unsupported as u32, 17);
}

#[test]
fn every_argument_error_is_an_invalid_argument() {
    use acacia_ffi_abi::ArgError;

    let errors = [
        ArgError::Null { len: Some(3) },
        ArgError::NegativeLength { len: -1 },
        ArgError::TooLarge { len: u64::MAX },
        ArgError::Misaligned { align: 4 },
        ArgError::InvalidUtf8 { valid_up_to: 0 },
    ];
    for err in errors {
        assert_eq!(StatusCode::from(err), StatusCode::InvalidArgument);
    }
}
