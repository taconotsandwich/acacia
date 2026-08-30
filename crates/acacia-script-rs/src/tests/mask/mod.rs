use super::*;

#[test]
fn each_callback_maps_to_its_engine_bit() {
    assert_eq!(Callback::Awake.mask_bit(), CallbackMask::CB_AWAKE);
    assert_eq!(Callback::OnEnable.mask_bit(), CallbackMask::CB_ON_ENABLE);
    assert_eq!(Callback::Start.mask_bit(), CallbackMask::CB_START);
    assert_eq!(Callback::Update.mask_bit(), CallbackMask::CB_UPDATE);
    assert_eq!(Callback::FixedUpdate.mask_bit(), CallbackMask::CB_FIXED);
    assert_eq!(Callback::LateUpdate.mask_bit(), CallbackMask::CB_LATE);
    assert_eq!(Callback::OnDisable.mask_bit(), CallbackMask::CB_ON_DISABLE);
    assert_eq!(Callback::OnDestroy.mask_bit(), CallbackMask::CB_DESTROY);
}

#[test]
fn bits_are_eight_distinct_powers_of_two() {
    let mut seen = 0u16;
    for cb in Callback::ALL {
        let bit = cb.mask_bit();
        assert_eq!(bit.count_ones(), 1, "{cb:?} bit is not a single bit");
        assert_eq!(seen & bit, 0, "{cb:?} bit overlaps another");
        seen |= bit;
    }
    assert_eq!(seen, CallbackMask::ALL.0);
}

#[test]
fn combine_ors_bits_into_a_mask() {
    let mask = combine([
        Callback::Start.mask_bit(),
        Callback::Update.mask_bit(),
        Callback::OnDestroy.mask_bit(),
    ]);
    assert!(mask.has(CallbackMask::CB_START));
    assert!(mask.has(CallbackMask::CB_UPDATE));
    assert!(mask.has(CallbackMask::CB_DESTROY));
    assert!(!mask.has(CallbackMask::CB_AWAKE));
    assert!(!mask.has(CallbackMask::CB_FIXED));
}

#[test]
fn combine_all_equals_callback_mask_all() {
    let mask = combine(Callback::ALL.iter().map(|cb| cb.mask_bit()));
    assert_eq!(mask, CallbackMask::ALL);
}

#[test]
fn combine_empty_is_none() {
    assert_eq!(combine([]), CallbackMask::NONE);
}

#[test]
fn names_are_trait_and_snake_method() {
    assert_eq!(Callback::FixedUpdate.trait_name(), "FixedUpdate");
    assert_eq!(Callback::FixedUpdate.method_name(), "fixed_update");
    assert_eq!(Callback::OnEnable.trait_name(), "OnEnable");
    assert_eq!(Callback::OnEnable.method_name(), "on_enable");
}
