use acacia_ecs::World;
use acacia_ui_api::{
    AbiType, UiDispatchOutcome, UiListenerCall, UiListenerHost, UiListenerHostKind, UiListenerHosts, UiListenerId,
};

pub(crate) fn install(world: &mut World) {
    if world.get_resource::<UiListenerHosts>().is_none() {
        world.insert_resource(UiListenerHosts::default());
    }
    world
        .resource_mut::<UiListenerHosts>()
        .set(UiListenerHostKind::Managed, ManagedListeners);
}

struct ManagedListeners;

impl UiListenerHost for ManagedListeners {
    fn dispatch(&self, world: &mut World, calls: &[UiListenerCall<'_>], outcome: &mut UiDispatchOutcome) {
        let Some(first) = calls.first() else { return };
        let word = u32::from(outcome.default_prevented)
            | (u32::from(outcome.propagation_stopped) << 1)
            | (u32::from(outcome.immediate_propagation_stopped) << 2);
        let mut payload = Vec::new();
        payload.extend_from_slice(&word.to_le_bytes());
        payload.extend_from_slice(
            &u32::try_from(calls.len())
                .expect("UI listener batch length")
                .to_le_bytes(),
        );
        for call in calls {
            payload.extend_from_slice(&call.listener.value().to_le_bytes());
            payload.extend_from_slice(&u32::from(call.options.passive.get()).to_le_bytes());
            payload.extend_from_slice(&u32::from(call.options.once.get()).to_le_bytes());
        }
        let record = payload.len();
        payload.resize(record + <acacia_ui_api::UiActionEvent as AbiType>::ABI_SIZE as usize, 0);
        first.action.abi_write(&mut payload[record..]);
        payload.extend_from_slice(first.arena);
        if let Some(word) = acacia_scripting_ffi::systems::dispatch_ui_event(world, payload) {
            outcome.default_prevented |= word & 1 != 0;
            outcome.propagation_stopped |= word & 2 != 0;
            outcome.immediate_propagation_stopped |= word & 4 != 0;
        }
    }

    fn remove(&self, _: &mut World, _: UiListenerId) {
        // Managed once listeners retire before invocation; explicit removal retires after its command succeeds.
    }
}
