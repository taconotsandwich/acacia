use super::*;
use acacia_gpu::{AddressSpace, PowerClass};
use acacia_scripting_core::error_buffer::peek_last_error;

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
    assert_eq!(copy_snapshot(bytes, &mut []), -required);
    let mut output = vec![MaybeUninit::new(0_u8); bytes.len()];
    assert_eq!(
        copy_snapshot(bytes, &mut output[..bytes.len() - 1]),
        -required
    );
    assert!(output.iter().all(|byte| {
        // SAFETY: every slot was initialized to 0 above.
        unsafe { byte.assume_init() == 0 }
    }));
    assert_eq!(copy_snapshot(bytes, &mut output), required);
    let output: Vec<u8> = output
        .iter()
        .map(|byte| {
            // SAFETY: copy_snapshot returned the full length, so it wrote every slot.
            unsafe { byte.assume_init() }
        })
        .collect();
    assert_eq!(output, bytes);
}

#[test]
fn snapshot_negative_length_names_the_buffer() {
    let mut output = [0_u8; 4];
    // SAFETY: `output` is 4 writable bytes; the negative length is rejected before any write.
    let written = unsafe { acacia_graphics_snapshot(output.as_mut_ptr(), -1) };
    assert_eq!(written, i32::MIN);
    assert_eq!(peek_last_error(), "out_buf: negative length -1");
    assert_eq!(output, [0; 4]);
}

#[test]
fn snapshot_null_buffer_with_length_is_a_size_query() {
    // SAFETY: a null buffer is a size query; nothing is written.
    let written = unsafe { acacia_graphics_snapshot(std::ptr::null_mut(), 8) };
    assert_eq!(written, i32::MIN);
    assert_eq!(peek_last_error(), "graphics runtime info is unavailable");
}
