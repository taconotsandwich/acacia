use super::*;

#[test]
fn script_type_id_from_name_matches_inline_xxh64() {
    for name in ["MyGame.PlayerController", "my_game::PlayerController", ""] {
        let expected = xxhash_rust::xxh64::xxh64(name.as_bytes(), 0);
        let id = ScriptTypeId::from_name(name);
        assert_eq!(id.value(), expected);
        assert_eq!(id, ScriptTypeId::from_raw_unchecked(expected));
    }
}

#[test]
fn callback_mask_has_checks_bits() {
    let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE);
    assert!(mask.has(CallbackMask::CB_START));
    assert!(mask.has(CallbackMask::CB_UPDATE));
    assert!(!mask.has(CallbackMask::CB_FIXED));
    assert!(!mask.has(CallbackMask::CB_LATE));
    assert!(!mask.has(CallbackMask::CB_DESTROY));
}

#[test]
fn callback_mask_holds_bits_above_the_first_byte() {
    // The mask is 32 bits wide. Bits 8..14 are the application callbacks; the
    // bits above carry none, but the type must store and test them, or a
    // narrower mask would go unnoticed until one is claimed.
    let spare = 1 << 31;
    let mask = CallbackMask(CallbackMask::CB_AWAKE | spare);
    assert_eq!(mask.0, 0x8000_0001);
    assert!(mask.has(spare));
    assert!(mask.has(CallbackMask::CB_AWAKE));
    assert!(!mask.has(1 << 15));
    assert!(!mask.has(1 << 30));
    assert!(
        CallbackMask::ALL.has(CallbackMask::CB_APPLICATION_QUIT),
        "a callback above the first byte is a real member of ALL"
    );
    assert!(
        CallbackMask::ALL.has(CallbackMask::CB_LOW_MEMORY),
        "the highest claimed bit is a real member of ALL"
    );
    assert!(!CallbackMask::ALL.has(spare), "ALL claims no spare bit");
}

#[test]
fn callback_mask_all_has_every_bit() {
    let mask = CallbackMask::ALL;
    assert!(mask.has(CallbackMask::CB_START));
    assert!(mask.has(CallbackMask::CB_UPDATE));
    assert!(mask.has(CallbackMask::CB_FIXED));
    assert!(mask.has(CallbackMask::CB_LATE));
    assert!(mask.has(CallbackMask::CB_DESTROY));
    assert!(mask.has(CallbackMask::CB_AWAKE));
    assert!(mask.has(CallbackMask::CB_ON_ENABLE));
    assert!(mask.has(CallbackMask::CB_ON_DISABLE));
    assert!(mask.has(CallbackMask::CB_APPLICATION_QUIT));
    assert!(mask.has(CallbackMask::CB_APPLICATION_FOCUS_GAINED));
    assert!(mask.has(CallbackMask::CB_APPLICATION_FOCUS_LOST));
    assert!(mask.has(CallbackMask::CB_APPLICATION_SUSPENDED));
    assert!(mask.has(CallbackMask::CB_APPLICATION_RESUMED));
    assert!(mask.has(CallbackMask::CB_LOW_MEMORY));
}

#[test]
fn callback_mask_none_has_no_bits() {
    let mask = CallbackMask::NONE;
    assert!(!mask.has(CallbackMask::CB_START));
    assert!(!mask.has(CallbackMask::CB_UPDATE));
    assert!(!mask.has(CallbackMask::CB_FIXED));
    assert!(!mask.has(CallbackMask::CB_LATE));
    assert!(!mask.has(CallbackMask::CB_DESTROY));
    assert!(!mask.has(CallbackMask::CB_AWAKE));
    assert!(!mask.has(CallbackMask::CB_ON_ENABLE));
    assert!(!mask.has(CallbackMask::CB_ON_DISABLE));
    assert!(!mask.has(CallbackMask::CB_APPLICATION_QUIT));
    assert!(!mask.has(CallbackMask::CB_APPLICATION_FOCUS_GAINED));
    assert!(!mask.has(CallbackMask::CB_APPLICATION_FOCUS_LOST));
    assert!(!mask.has(CallbackMask::CB_APPLICATION_SUSPENDED));
    assert!(!mask.has(CallbackMask::CB_APPLICATION_RESUMED));
    assert!(!mask.has(CallbackMask::CB_LOW_MEMORY));
}
