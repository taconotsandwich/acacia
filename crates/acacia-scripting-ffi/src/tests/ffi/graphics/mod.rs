use super::*;
use acacia_gpu::{AddressSpace, PowerClass};

#[test]
fn unavailable_fact_has_no_fabricated_value() {
    let snapshot = fact_snapshot(&Fact::<AddressSpace>::unavailable());
    assert_eq!(snapshot.quality, FactQuality::Unavailable);
    assert_eq!(snapshot.value, None);
}

#[test]
fn independent_topology_facts_keep_their_quality() {
    let address = fact_snapshot(&Fact::exact(AddressSpace::Unified));
    let power = fact_snapshot(&Fact::inferred(PowerClass::Variable));
    assert_eq!(address.quality, FactQuality::Exact);
    assert_eq!(address.value, Some(AddressSpace::Unified));
    assert_eq!(power.quality, FactQuality::Inferred);
    assert_eq!(power.value, Some(PowerClass::Variable));
}

#[test]
fn snapshot_copy_uses_two_call_buffer_contract() {
    let bytes = br#"{"active_backend":{"id":1,"name":"metal"}}"#;
    let required = i32::try_from(bytes.len()).unwrap();
    assert_eq!(copy_snapshot(bytes, std::ptr::null_mut(), 0), -required);
    let mut output = vec![0_u8; bytes.len()];
    assert_eq!(
        copy_snapshot(bytes, output.as_mut_ptr(), required - 1),
        -required
    );
    assert_eq!(
        copy_snapshot(bytes, output.as_mut_ptr(), required),
        required
    );
    assert_eq!(output, bytes);
}
