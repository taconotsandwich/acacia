use super::*;

#[test]
fn script_type_id_from_name_matches_inline_xxh64() {
    // The rest of the codebase derives ids inline as
    // `ScriptTypeId(xxh64(name, 0))`; `from_name` must be byte-identical so
    // it is a safe single source of truth for the shared hash space.
    for name in ["MyGame.PlayerController", "my_game::PlayerController", ""] {
        assert_eq!(
            ScriptTypeId::from_name(name),
            ScriptTypeId(xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)),
        );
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
    // The mask is sixteen bits wide. Bits 8..11 are the application callbacks;
    // bits 11..16 carry none yet, but the type must already store and test them,
    // or narrowing it back to a byte would go unnoticed until one is claimed.
    let spare = 1u16 << 11;
    let mask = CallbackMask(CallbackMask::CB_AWAKE | spare);
    assert_eq!(mask.0, 0x0801);
    assert!(mask.has(spare));
    assert!(mask.has(CallbackMask::CB_AWAKE));
    assert!(!mask.has(1 << 12));
    assert!(
        CallbackMask::ALL.has(CallbackMask::CB_APPLICATION_QUIT),
        "a callback above the first byte is a real member of ALL"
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
}
