use super::{ToolModifiers, ToolResponse};

#[test]
fn tool_response_codes_round_trip_and_reject_unknown_values() {
    for (code, expected) in [
        (0, Some(ToolResponse::Ignored)),
        (1, Some(ToolResponse::Handled)),
        (2, Some(ToolResponse::Captured)),
        (-1, None),
        (3, None),
    ] {
        assert_eq!(ToolResponse::from_code(code), expected, "code={code}");
        if let Some(response) = expected {
            assert_eq!(response as i32, code);
        }
    }
}

#[test]
fn tool_modifiers_pack_bits_in_interop_order() {
    assert_eq!(ToolModifiers::default().bits(), 0);
    assert_eq!(
        ToolModifiers {
            shift: true,
            control: false,
            alt: true,
            meta: true,
        }
        .bits(),
        0b1101
    );
}
