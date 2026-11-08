use crate::{ArgError, Len};

#[test]
fn every_length_type_converts_its_non_negative_values() {
    assert_eq!((0i32.to_usize(), 7i32.to_usize()), (Ok(0), Ok(7)));
    assert_eq!((0i64.to_usize(), 7i64.to_usize()), (Ok(0), Ok(7)));
    assert_eq!((0isize.to_usize(), 7isize.to_usize()), (Ok(0), Ok(7)));
    assert_eq!(
        (0u32.to_usize(), u32::MAX.to_usize()),
        (Ok(0), Ok(u32::MAX as usize))
    );
    assert_eq!(
        (0usize.to_usize(), usize::MAX.to_usize()),
        (Ok(0), Ok(usize::MAX))
    );
    #[cfg(target_pointer_width = "64")]
    assert_eq!(u64::MAX.to_usize(), Ok(usize::MAX));
    #[cfg(target_pointer_width = "32")]
    assert_eq!(
        u64::MAX.to_usize(),
        Err(ArgError::TooLarge { len: u64::MAX })
    );
}

#[test]
fn a_signed_length_below_zero_is_negative() {
    assert_eq!(
        (-1i32).to_usize(),
        Err(ArgError::NegativeLength { len: -1 })
    );
    assert_eq!(
        i64::MIN.to_usize(),
        Err(ArgError::NegativeLength { len: i64::MIN })
    );
    assert_eq!(
        isize::MIN.to_usize(),
        Err(ArgError::NegativeLength {
            len: isize::MIN as i64
        })
    );
}
