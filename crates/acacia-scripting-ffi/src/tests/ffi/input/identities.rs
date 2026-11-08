#[test]
fn action_ids_cross_ffi_without_offsets_or_narrowing() {
    let (mut world, native_id) = setup_world_with_action("Jump");
    let id = native_id;
    let found = enter_world(&mut world, |_| {
        let path = b"Test/Jump";
        unsafe { acacia_input_find_action(0, path.as_ptr(), path.len() as i32) }
    })
    .expect("no world is bound");
    assert_eq!(found, id);
    assert!(id > u64::from(u32::MAX));
}
