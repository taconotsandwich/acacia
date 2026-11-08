use super::*;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

static PANEL_CONTEXT: AtomicU64 = AtomicU64::new(0);
static PANEL_USER: AtomicI32 = AtomicI32::new(-2);

unsafe extern "C" fn record_panel(context: u64, user: i32) -> u8 {
    PANEL_CONTEXT.store(context, Ordering::Relaxed);
    PANEL_USER.store(user, Ordering::Relaxed);
    1
}

#[test]
fn binding_panel_calls_the_typed_provider_callback() {
    let mut world = setup_world_with_input();
    let layout = super::super::bindings::intern(world.resource_mut::<InputResource>(), "Gamepad");
    enter_world(&mut world, |_| {
        // SAFETY: `record_panel` stays callable for the whole test.
        let context = unsafe { acacia_input_provider_create(0, Some(record_panel)) };
        assert_ne!(context, 0);
        let name = b"Pad";
        let mut device = MaybeUninit::uninit();
        // SAFETY: `name` borrows the static 3-byte literal `Pad` and its exact length is passed as
        // `name_len`; `device` is a local slot borrowed exclusively for the out parameter.
        let status = unsafe {
            acacia_input_provider_add_device(
                context,
                layout,
                name.as_ptr(),
                name.len() as i32,
                0,
                Some(&mut device),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        let mut opened = MaybeUninit::uninit();
        assert_eq!(
            acacia_input_open_binding_panel(0, Some(&mut opened)),
            StatusCode::Ok
        );
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { opened.assume_init() }, 1);
        assert_eq!(PANEL_CONTEXT.load(Ordering::Relaxed), context);
        assert_eq!(PANEL_USER.load(Ordering::Relaxed), 0);
        assert_eq!(acacia_input_provider_close(context), StatusCode::Ok);
    })
    .expect("no world is bound");
}
