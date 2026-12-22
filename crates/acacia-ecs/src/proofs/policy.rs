use super::*;
use crate::engine::ActivityPolicySeal;

#[kani::proof]
#[kani::unwind(5)]
fn required_component_visibility() {
    let row_bits: u64 = kani::any();
    let a_bits: u64 = kani::any();
    let b_bits: u64 = kani::any();
    let row: usize = kani::any();
    let count: usize = kani::any();
    let disabled: bool = kani::any();
    kani::assume(row < 64 && count <= 2);
    let rows = ActivityBits::proof_word(row_bits);
    let a = ActivityBits::proof_word(a_bits);
    let b = ActivityBits::proof_word(b_bits);
    let mut components = SmallVec::new();
    if count >= 1 {
        components.push(&a);
    }
    if count == 2 {
        components.push(&b);
    }
    let gate = RowGate {
        self_disabled: disabled,
        rows: &rows,
        components,
    };
    let active = gate.active_mask(0) & (1 << row) != 0;
    let expected = !disabled
        && row_bits & (1 << row) == 0
        && (count < 1 || a_bits & (1 << row) == 0)
        && (count < 2 || b_bits & (1 << row) == 0);
    assert_eq!(active, expected);
    let payload: u32 = kani::any();
    let (activity, value) = IncludeInactive::item(active, payload);
    assert_eq!(value, payload);
    assert_eq!(activity.is_active(), expected);
    assert_eq!(Active::item(active, payload), payload);
    kani::cover!(true, "proof input is reachable");
}
