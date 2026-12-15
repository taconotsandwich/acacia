//! Bound callbacks for synchronous UI dispatch.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::any::Any;

use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_ui_api::{
    UiCommandId, UiCommandListener, UiCommandResultValueData, UiDirectResult, UiDispatchOutcome, UiElementId,
    UiEventId, UiEventPhase, UiListenerCall, UiListenerHost, UiListenerHostKind, UiListenerHosts, UiListenerId,
    UiListenerOptions, UiMessage, UiMessageRootKind, UiMessageWriter, UiPresentationCommand, UiPresentationCommandData,
    UiPresentationCommands as UiCommandBatch,
};
use acacia_ui_script::{UiEvent, UiPresentationCommands, execute_presentation_message, ui_script_command_system};

use crate::lifecycle::NativeScriptStates;
use crate::methods::invoke_instance_callback;
use crate::registry::records::CallbackStatus;
use crate::{NativeScriptRegistry, ScriptCtx};

type Callback = dyn Fn(&mut dyn Any, &mut UiEvent<'_>, &mut ScriptCtx<'_>) -> CallbackStatus + Send + Sync;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ListenerInstance {
    pub(crate) entity: Entity,
    pub(crate) component: ComponentTypeId,
    pub(crate) identity: u64,
}

/// A UI event listener bound to one Rust script instance.
pub struct UiListener {
    instance: ListenerInstance,
    callback: Arc<Callback>,
}

impl UiListener {
    /// Bind a method to the instance whose callback owns `ctx`.
    pub fn method<S: 'static>(ctx: &ScriptCtx<'_>, method: fn(&mut S, &mut UiEvent<'_>, &mut ScriptCtx<'_>)) -> Self {
        Self {
            instance: ctx.ui_listener_instance(),
            callback: Arc::new(move |instance, event, ctx| {
                let invoke = || {
                    method(
                        instance.downcast_mut::<S>().expect("UI listener script type"),
                        event,
                        ctx,
                    )
                };
                #[cfg(feature = "plugin")]
                let completed = acacia_dylib::guard_entry_point("UI event listener", invoke).is_ok();
                #[cfg(not(feature = "plugin"))]
                let completed =
                    acacia_core::__private::panic::catch_unwind(core::panic::AssertUnwindSafe(invoke)).is_ok();
                if completed {
                    CallbackStatus::OK
                } else {
                    CallbackStatus::FAULT
                }
            }),
        }
    }

    /// Register this callback and attach it to `element` through the command wire.
    pub fn register(
        self,
        ctx: &mut ScriptCtx<'_>,
        element: UiElementId,
        event: UiEventId,
        phase: UiEventPhase,
        options: UiListenerOptions,
    ) -> Option<UiListenerId> {
        if self.instance != ctx.ui_listener_instance() {
            return None;
        }
        drop(ctx.resource_mut::<UiPresentationCommands>()?);
        let table = Arc::clone(&ctx.ui_listener_table()?.0);
        let listener = execute_add_listener(ctx.ui_world_ref(), element, event, phase, options)?;
        table.lock().insert(listener, self);
        Some(listener)
    }
}

fn execute_add_listener(
    world: &World,
    element: UiElementId,
    event: UiEventId,
    phase: UiEventPhase,
    options: UiListenerOptions,
) -> Option<UiListenerId> {
    let command = UiPresentationCommand::new(UiPresentationCommandData::AddEventListener(UiCommandListener {
        command: UiCommandId::new(1),
        element,
        listener: UiListenerId::ZERO,
        event,
        phase,
        host: UiListenerHostKind::Rust,
        options,
    }));
    let mut writer = UiMessageWriter::new(UiMessageRootKind::PresentationCommands);
    let commands = writer.push_list(&[command]).ok()?;
    let request = writer
        .finish(&UiCommandBatch {
            producing_frame: 0,
            commands,
        })
        .ok()?;
    let response = execute_presentation_message(world, &request).ok()?;
    let message = UiMessage::parse(&response).ok()?;
    let root: UiDirectResult = message.root().ok()?;
    let result = message.element(root.results, 0).ok()?;
    if result.error.is_present() {
        return None;
    }
    match result.value.data().ok()? {
        UiCommandResultValueData::Listener(id) if !id.is_zero() => Some(id),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct ListenerTable(Arc<Mutex<BTreeMap<UiListenerId, UiListener>>>);

impl Resource for ListenerTable {}

struct RustListenerHost(Arc<NativeScriptRegistry>);

impl UiListenerHost for RustListenerHost {
    fn dispatch(&self, world: &mut World, calls: &[UiListenerCall<'_>], outcome: &mut UiDispatchOutcome) {
        for &call in calls {
            if outcome.immediate_propagation_stopped {
                break;
            }
            let Some((instance, callback)) = world.get_resource::<ListenerTable>().and_then(|table| {
                let table = table.0.lock();
                let listener = table.get(&call.listener)?;
                Some((listener.instance, listener.callback.clone()))
            }) else {
                continue;
            };
            let live = world.get_resource::<NativeScriptStates>().is_some_and(|states| {
                states.attachment_identity(instance.entity, instance.component) == Some(instance.identity)
                    && states.is_lifecycle_active(instance.entity, instance.component)
            });
            if !live {
                continue;
            }
            let Some(entry) = self
                .0
                .iter()
                .find(|entry| entry.component_type_id() == Some(instance.component))
            else {
                continue;
            };
            let Some(mut event) = UiEvent::new(world, call, outcome) else {
                continue;
            };
            invoke_instance_callback(
                world,
                &self.0,
                instance.entity,
                instance.component,
                entry.name().as_str(),
                "UI event listener",
                |instance, ctx| callback(instance, &mut event, ctx),
            );
            ui_script_command_system(world);
        }
    }

    fn remove(&self, world: &mut World, listener: UiListenerId) {
        if let Some(table) = world.get_resource::<ListenerTable>() {
            table.0.lock().remove(&listener);
        }
    }
}

/// Register the Rust listener host for the linked script image.
pub fn install_ui_listener_host(world: &mut World, registry: Arc<NativeScriptRegistry>) {
    world.insert_resource(ListenerTable::default());
    if world.get_resource::<UiListenerHosts>().is_none() {
        world.insert_resource(UiListenerHosts::default());
    }
    world
        .get_resource_mut::<UiListenerHosts>()
        .expect("UI listener hosts")
        .set(UiListenerHostKind::Rust, RustListenerHost(registry));
}
