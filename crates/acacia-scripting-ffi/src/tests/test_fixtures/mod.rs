use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::ffi::world_ptr::uninstall_owned_world;

#[test]
fn the_test_world_holds_launch_values_only_when_asked() {
    for with_values in [true, false] {
        let handle = acacia_launch_values_test_world_install(with_values.into());
        assert_ne!(handle, 0);
        assert_eq!(
            read_world(|world| world.get_resource::<LaunchValues>().is_some()),
            Some(with_values)
        );
        assert!(uninstall_owned_world(handle));
    }
}

#[test]
fn the_test_world_never_replaces_a_bound_world() {
    let bound = acacia_launch_values_test_world_install(FfiBool::FALSE);
    assert_ne!(bound, 0);
    assert_eq!(acacia_launch_values_test_world_install(FfiBool::TRUE), 0);
    assert_eq!(peek_last_error(), "script world pointer already set");
    assert_eq!(
        read_world(|world| world.get_resource::<LaunchValues>().is_some()),
        Some(false)
    );
    assert!(uninstall_owned_world(bound));
}
