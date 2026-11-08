use acacia_app::{App, MinimalPlugins};
use acacia_input::provider::{DeviceInfo, InputProvider};
use acacia_input::{ControlPathInterner, DeviceId, RawInputEvent};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    PacketStatus, PacketView, ScriptDispatchControl,
};
use std::cell::RefCell;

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

#[test]
fn managed_providers_run_before_native_poll_and_action_callbacks() {
    ORDER.with(|order| order.borrow_mut().clear());
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(crate::ScriptingPlugin);
    app.add_plugin(acacia_input::InputPlugin);
    app.world
        .resource_mut::<acacia_input::InputResource>()
        .add_provider(Box::new(Provider));
    app.world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(dispatch);
    app.update();
    ORDER.with(|order| {
        assert_eq!(
            *order.borrow(),
            ["managed providers", "native input", "managed callbacks"]
        )
    });
}
