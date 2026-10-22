#[test]
fn action_ids_cross_ffi_without_offsets_or_narrowing() {
    let (mut world, native_id) = setup_world_with_action("Jump");
    let id = native_id;
    set_world_ptr(&mut world);
    let path = b"Test/Jump";
    let found = unsafe { acacia_input_find_action(0, path.as_ptr(), path.len() as i32) };
    clear_world_ptr();
    assert_eq!(found, id);
    assert!(id > u64::from(u32::MAX));
}
