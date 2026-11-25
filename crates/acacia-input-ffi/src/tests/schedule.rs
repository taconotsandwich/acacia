use acacia_app::{App, MinimalPlugins};
use acacia_input::provider::{DeviceInfo, InputProvider};
use acacia_input::{ControlPathInterner, DeviceId, RawInputEvent};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    PacketStatus, PacketView, ScriptDispatchControl,
};
use std::cell::RefCell;

use crate::{acacia_input_provider_close, acacia_input_provider_create};

thread_local! { static ORDER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) }; }

struct Provider;
impl InputProvider for Provider {
    fn devices(&self) -> &[DeviceInfo] {
        &[]
    }
    fn poll(
        &mut self,
        _: &mut Vec<RawInputEvent>,
        _: &mut Vec<acacia_input::raw::TextInputEvent>,
        _: &mut ControlPathInterner,
    ) {
        ORDER.with(|order| order.borrow_mut().push("native input"));
    }
    fn set_haptics(&mut self, _: DeviceId, _: f32, _: f32, _: f32) {}
    fn stop_haptics(&mut self, _: DeviceId) {}
}

unsafe extern "C" fn dispatch(ptr: *mut u8, len: u32) -> u32 {
    // SAFETY: this mock is only installed as `ScriptDispatcher::dispatch_packet`, which the native
    // control and phase crossings call with the non-null pointer and exact length of their own
    // packet Vec, mutably borrowed for the call, so `ptr` addresses `len` initialized, writable
    // bytes exclusive to this callback; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(ptr, len as usize) };
    let view = PacketView::decode_request(packet).unwrap();
    let header = view.header();
    if header.opcode == Opcode::DispatchControl {
        for control in view
            .records::<DispatchControlRecord>(
                header.records_offset,
                header.record_count,
                "controls",
            )
            .unwrap()
        {
            let name = match control.control {
                ScriptDispatchControl::InputProviders => Some("managed providers"),
                ScriptDispatchControl::PumpEvents => Some("managed callbacks"),
                _ => None,
            };
            if let Some(name) = name {
                ORDER.with(|order| order.borrow_mut().push(name));
            }
        }
    }
    packet.fill(0);
    PacketHeader {
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        transaction_id: 0,
        ..header
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

fn app_with_managed_dispatch() -> App {
    ORDER.with(|order| order.borrow_mut().clear());
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    crate::register();
    app.add_plugin(acacia_scripting_ffi::ScriptingPlugin);
    app.add_plugin(acacia_input::InputPlugin);
    app.world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(dispatch);
    app
}

fn open_provider(app: &mut App) -> u64 {
    let context = enter_world(&mut app.world, |_| acacia_input_provider_create(0, None))
        .expect("no world is bound");
    assert_ne!(context, 0);
    context
}

fn take_order() -> Vec<&'static str> {
    ORDER.with(|order| order.take())
}

#[test]
fn managed_providers_run_before_native_poll_and_action_callbacks() {
    let mut app = app_with_managed_dispatch();
    app.world
        .resource_mut::<acacia_input::InputResource>()
        .add_provider(Box::new(Provider));
    open_provider(&mut app);
    app.update();
    assert_eq!(
        take_order(),
        ["managed providers", "native input", "managed callbacks"]
    );
}

#[test]
fn the_provider_control_reaches_managed_code_only_while_a_provider_is_open() {
    let mut app = app_with_managed_dispatch();

    // A managed build without the input package never opens a context, and
    // rejects this control as a fatal packet error.
    app.update();
    assert_eq!(take_order(), ["managed callbacks"]);

    let context = open_provider(&mut app);
    app.update();
    assert_eq!(take_order(), ["managed providers", "managed callbacks"]);

    let closed = enter_world(&mut app.world, |_| acacia_input_provider_close(context))
        .expect("no world is bound");
    assert_eq!(closed, StatusCode::Ok);
    app.update();
    assert_eq!(take_order(), ["managed callbacks"]);
}
