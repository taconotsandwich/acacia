//! This binary uses only the test host's export retention. Linking the
//! generated engine export list here would mask missing managed callbacks.
#![cfg(all(feature = "test-harness", any(unix, windows)))]

use acacia_ecs::World;
use acacia_script_cs::StatusCode;
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::test_harness::retain_core_ffi_exports;

#[test]
fn a_managed_host_can_install_zones_through_the_main_program() {
    retain_core_ffi_exports();
    #[cfg(unix)]
    let program = libloading::os::unix::Library::this();
    #[cfg(windows)]
    let program = libloading::os::windows::Library::this().expect("open the current program");

    // SAFETY: the host exports acacia_zone_install with this exact C ABI.
    // The main program remains loaded throughout the call.
    let install = unsafe { program.get::<extern "C" fn() -> StatusCode>(c"acacia_zone_install") }
        .expect("resolve the managed zone registration entry point");
    let mut world = World::new();
    enter_world(&mut world, |_| assert_eq!(install(), StatusCode::Ok)).unwrap();
}
