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
    // The mask is sixteen bits wide. Bits 8..16 carry no callback today, but
    // the type must already store and test them, or narrowing it back to a
    // byte would go unnoticed until a callback claims one.
    let high = 1u16 << 8;
    let mask = CallbackMask(CallbackMask::CB_AWAKE | high);
    assert_eq!(mask.0, 0x0101);
    assert!(mask.has(high));
    assert!(mask.has(CallbackMask::CB_AWAKE));
    assert!(!mask.has(1 << 9));
    assert!(
        !CallbackMask::ALL.has(high),
        "ALL is still the eight low bits"
    );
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
}
