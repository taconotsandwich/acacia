use std::string::ToString;

use crate::{ArgError, required};

#[test]
fn display_adds_the_offending_value_to_the_reason() {
    let cases = [
        (ArgError::Null { len: None }, "null pointer"),
        (
            ArgError::Null { len: Some(3) },
            "null pointer with length 3",
        ),
        (ArgError::NegativeLength { len: -1 }, "negative length -1"),
        (
            ArgError::TooLarge { len: u64::MAX },
            "length too large: 18446744073709551615",
        ),
        (
            ArgError::Misaligned { align: 4 },
            "misaligned pointer for alignment 4",
        ),
        (
            ArgError::InvalidUtf8 { valid_up_to: 2 },
            "invalid UTF-8 at byte 2",
        ),
    ];
    for (err, text) in cases {
        assert_eq!(err.to_string(), text);
        assert!(text.starts_with(err.reason()), "{text} keeps its reason");
    }
}

#[test]
fn required_turns_a_null_value_into_an_error() {
    assert_eq!(required(None::<&u32>), Err(ArgError::Null { len: None }));
    assert_eq!(required(Some(&5u32)), Ok(&5));
}
