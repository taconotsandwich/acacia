use super::*;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::abi::out_value;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

static PANEL_CONTEXT: AtomicU64 = AtomicU64::new(0);
static PANEL_USER: AtomicI32 = AtomicI32::new(-2);

extern "C" fn record_panel(context: u64, user: i32) -> u8 {
    PANEL_CONTEXT.store(context, Ordering::Relaxed);
    PANEL_USER.store(user, Ordering::Relaxed);
    1
}

#[test]
fn binding_panel_calls_the_typed_provider_callback() {
    let mut world = setup_world_with_input();
    let layout = super::super::bindings::intern(world.resource_mut::<InputResource>(), "Gamepad");
    enter_world(&mut world, |_| {
        let context = acacia_input_provider_create(0, Some(record_panel));
        assert_ne!(context, 0);
        let name = b"Pad";
        // SAFETY: `name` borrows the static 3-byte literal `Pad` and its exact length is passed as
        // `name_len`; `device` is a local slot borrowed exclusively for the out parameter.
        let (status, _) = out_value(|out| unsafe {
            acacia_input_provider_add_device(
                context,
                layout,
                name.as_ptr(),
                name.len() as i32,
                0,
                out,
            )
        });
        assert_eq!(status, StatusCode::Ok);
        let mut opened = 0_u8;
        assert_eq!(
            acacia_input_open_binding_panel(0, Out::from(&mut opened)),
            StatusCode::Ok
        );
        assert_eq!(opened, 1);
        assert_eq!(PANEL_CONTEXT.load(Ordering::Relaxed), context);
        assert_eq!(PANEL_USER.load(Ordering::Relaxed), 0);
        assert_eq!(acacia_input_provider_close(context), StatusCode::Ok);
    })
    .expect("no world is bound");
}
