use super::*;
use acacia_ffi_abi::Out;
use acacia_ffi_abi::out_value;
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
    let layout = super::super::names::intern(InputState::of_mut(&mut world.resource_mut::<Input>()), "Gamepad");
    enter_world(&mut world, |_| {
        let context = acacia_input_provider_create(0, Some(record_panel));
        assert_ne!(context, 0);
        let name = b"Pad";
        // SAFETY: `name` borrows the static 3-byte literal `Pad` and its exact length is passed as
        // `name_len`; `device` is a local slot borrowed exclusively for the out parameter.
        let (status, _) = out_value(|out| unsafe {
            acacia_input_provider_add_device(context, layout, name.as_ptr(), name.len() as i32, 0, out)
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

#[test]
fn managed_provider_custom_actions_display_glyph_and_map_change_tracking() {
    let config = input_asset(
        r#"
[valueTypes.Hand]
fields = [
  { name = "B0", type = "Button" },
  { name = "B1", type = "Button" },
  { name = "B2", type = "Button" },
  { name = "B3", type = "Button" },
]

[maps.Test.actions.Hand]
type = "PassThrough"
value = "Hand"
[[maps.Test.actions.Hand.bindings]]
path = "Keyboard/Space"

[maps.Other.actions.Ping]
type = "Button"
[[maps.Other.actions.Ping.bindings]]
path = "Keyboard/Enter"
"#,
    );
    let mut res = InputState::new();
    let prepared = res.prepare_asset_maps("fixture", &config).unwrap();
    res.apply_prepared_asset_maps(prepared);
    let action_id = res.action_maps.action_id("Test/Hand").unwrap().0;
    let type_id = acacia_input::custom_value_type_id("Hand");
    let schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    let other_map = res.action_maps.maps["Other"].map_id;
    let first_map = res.action_maps.maps["Test"].map_id;
    res.primary_mut()
        .context_stack
        .push(acacia_input::InputContextDescriptor {
            name: "Base".into(),
            map: "Test".into(),
            priority: 0,
            blocking: acacia_input::InputBlocking::None,
        })
        .unwrap();
    let mut world = World::new();
    world.insert_resource(res.into_input());

    let layout = super::super::names::intern(InputState::of_mut(&mut world.resource_mut::<Input>()), "Gamepad");
    let south = super::super::names::intern(InputState::of_mut(&mut world.resource_mut::<Input>()), "Gamepad/South");
    let glyph_bytes: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

    enter_world(&mut world, |scope| {
        let context = acacia_input_provider_create(1, None);
        assert_ne!(context, 0);
        let mut device = 0u32;
        let dev_name = b"CustomPad";
        // SAFETY: `dev_name` borrows static bytes of exact length `dev_name.len()`.
        let status = unsafe {
            acacia_input_provider_add_device(
                context,
                layout,
                dev_name.as_ptr(),
                dev_name.len() as i32,
                0,
                Out::from(&mut device),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_input_pair_device(0, device), StatusCode::Ok);

        let label = b"JumpBtn";
        // SAFETY: `label` borrows static bytes of exact length `label.len()` and `glyph_bytes` has 16 bytes.
        let status = unsafe {
            acacia_input_provider_display(
                context,
                device,
                south,
                label.as_ptr(),
                label.len() as i32,
                Some(&glyph_bytes),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_input_test_world_poll_providers(), StatusCode::Ok);

        let display_id = acacia_input_device_display_name(device, south);
        assert_ne!(display_id, 0);
        let mut out_label = [0u8; 32];
        // SAFETY: `out_label` holds 32 writable bytes matching capacity 32.
        let out_len = unsafe { acacia_input_interned_name(display_id, 0, out_label.as_mut_ptr(), 32) };
        assert_eq!(&out_label[..out_len as usize], b"JumpBtn");

        let mut read_glyph = [0u8; 16];
        assert_eq!(acacia_input_device_glyph(device, south, Out::from(&mut read_glyph)), 1);
        assert_eq!(read_glyph, glyph_bytes);

        let payload = [1u8, 0, 0, 0];
        let val = FfiControlValue {
            value_type: 255,
            value_f0: 0.0,
            value_f1: 0.0,
            value_f2: 0.0,
            value_f3: 0.0,
            value_f4: 0.0,
            value_f5: 0.0,
            value_f6: 0.0,
            custom_type_id: type_id,
            custom_schema_hash: schema_hash,
            custom_actuated: 1,
            payload_len: 4,
        };
        // SAFETY: `payload` holds 4 readable bytes matching `val.payload_len`.
        let status = unsafe { acacia_input_provider_write_action(context, 0, action_id, Some(&val), payload.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            InputState::of_mut(&mut world.resource_mut::<Input>())
                .poll_tick(1.0 / 60.0)
                .unwrap();
            InputState::of_mut(&mut world.resource_mut::<Input>())
                .poll_tick(1.0 / 60.0)
                .unwrap();
        });
        let mut map_user = -1;
        let mut map_ids = [0u64; 4];
        // SAFETY: `map_ids` holds 4 writable u64s matching capacity 4.
        let count1 =
            unsafe { acacia_input_provider_take_maps(context, Out::from(&mut map_user), map_ids.as_mut_ptr(), 4) };
        assert_eq!(count1, 1);
        assert_eq!(map_ids[0], first_map.0);
        // SAFETY: as above.
        let count2 =
            unsafe { acacia_input_provider_take_maps(context, Out::from(&mut map_user), map_ids.as_mut_ptr(), 4) };
        assert_eq!(count2, -1);

        scope.with_mut(|world| {
            let mut input = world.resource_mut::<Input>();
            let input = InputState::of_mut(&mut input);
            input
                .primary_mut()
                .context_stack
                .push(acacia_input::InputContextDescriptor {
                    name: "Overlay".into(),
                    map: "Other".into(),
                    priority: 1,
                    blocking: acacia_input::InputBlocking::None,
                })
                .unwrap();
            input.poll_tick(1.0 / 60.0).unwrap();
        });
        // SAFETY: as above.
        let count3 =
            unsafe { acacia_input_provider_take_maps(context, Out::from(&mut map_user), map_ids.as_mut_ptr(), 4) };
        assert_eq!(count3, 2);
        assert!(map_ids[..2].contains(&first_map.0));
        assert!(map_ids[..2].contains(&other_map.0));

        assert_eq!(acacia_input_provider_close(context), StatusCode::Ok);
    })
    .expect("no world is bound");
}
