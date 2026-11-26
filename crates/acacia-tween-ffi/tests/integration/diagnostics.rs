use acacia_scripting_core::abi::Out;

#[test]
fn scheduled_diagnostics_bridge_checks_pointers_and_copies_the_same_records() {
    use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
    let mut world = acacia_ecs::World::new();
    enter_world(&mut world, |_scope| {
        let mut values = [acacia_tween_ffi::TweenAdvanceDiagnosticFfi::default(); 9];
        let mut count = 0;
        // SAFETY: arrays and count remain aligned, disjoint and valid for the calls.
        unsafe {
            assert_eq!(
                acacia_tween_ffi::acacia_tween_copy_scheduled_diagnostics(
                    values.as_mut_ptr(),
                    9,
                    Out::from(&mut count)
                ),
                StatusCode::Ok
            );
            assert_eq!(count, 8);
            assert_eq!(
                acacia_tween_ffi::acacia_tween_copy_scheduled_diagnostics(
                    std::ptr::null_mut(),
                    0,
                    Out::from(&mut count)
                ),
                StatusCode::Ok
            );
            assert_eq!(count, 0);
            assert_eq!(
                acacia_tween_ffi::acacia_tween_copy_scheduled_diagnostics(
                    std::ptr::null_mut(),
                    1,
                    Out::from(&mut count)
                ),
                StatusCode::InvalidArgument
            );
        }
        for (index, value) in values[..8].iter().enumerate() {
            assert_eq!(value.clock as usize, index % 2);
            assert_eq!(value.phase as usize, index / 2);
            assert_eq!(value.has_error, 0);
        }
    })
    .unwrap();
}
