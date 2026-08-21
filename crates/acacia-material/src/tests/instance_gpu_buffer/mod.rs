use super::*;

#[test]
fn buffer_size_for_zero_uses_minimum_one_element() {
    assert_eq!(buffer_size_for(0), INSTANCE_DATA_SIZE);
}

#[test]
fn buffer_size_for_default_capacity() {
    assert_eq!(
        buffer_size_for(DEFAULT_INSTANCE_CAPACITY),
        DEFAULT_INSTANCE_CAPACITY as u64 * INSTANCE_DATA_SIZE,
    );
}

#[test]
fn instance_data_size_constant_matches_struct() {
    assert_eq!(
        std::mem::size_of::<InstanceData>() as u64,
        INSTANCE_DATA_SIZE
    );
}
