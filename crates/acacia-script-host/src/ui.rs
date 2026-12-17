//! Bound callbacks for synchronous UI dispatch.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::any::Any;

use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_ui_api::{
    UICommandId, UICommandListener, UICommandListenerId, UICommandResultValueData, UIDirectResult, UIDispatchOutcome,
    UIElementId, UIEventId, UIEventPhase, UIListenerCall, UIListenerHost, UIListenerHostKind, UIListenerHosts,
    UIListenerId, UIListenerOptions, UIMessage, UIMessageRootKind, UIMessageWriter, UIPresentationCommand,
    UIPresentationCommandData, UIPresentationCommands as UICommandBatch,
};
use acacia_ui_script::{
    UIEvent, UIPresentationCommands, canvas_owns_element, canvas_owns_listener, execute_presentation_message,
    ui_script_command_system,
};

use crate::lifecycle::NativeScriptStates;
use crate::methods::invoke_instance_callback;
use crate::registry::records::CallbackStatus;
use crate::{ctx::ScriptCtx, registry::NativeScriptRegistry};

type Callback = dyn Fn(&mut dyn Any, &mut UIEvent<'_>, &mut ScriptCtx<'_>) -> CallbackStatus + Send + Sync;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ListenerInstance {
    pub(crate) entity: Entity,
    pub(crate) component: ComponentTypeId,
    pub(crate) identity: u64,
}

/// A UI event listener bound to one Rust script instance.
pub struct UIListener {
    instance: ListenerInstance,
    callback: Arc<Callback>,
}

impl UIListener {
    /// Bind a method to the instance whose callback owns `ctx`.
    pub fn method<S: 'static>(ctx: &ScriptCtx<'_>, method: fn(&mut S, &mut UIEvent<'_>, &mut ScriptCtx<'_>)) -> Self {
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
}

/// Script-facing UI presentation surface for one mounted canvas.
pub struct UIPresentation<'a, 'w> {
    ctx: &'a mut ScriptCtx<'w>,
    canvas: Entity,
}

impl<'a, 'w> UIPresentation<'a, 'w> {
    pub(crate) fn new(ctx: &'a mut ScriptCtx<'w>, canvas: Entity) -> Self {
        Self { ctx, canvas }
    }

    /// Register `listener` on `element` when `element` belongs to this canvas.
    pub fn add_event_listener(
        &mut self,
        element: UIElementId,
        event_id: UIEventId,
        phase: UIEventPhase,
        options: UIListenerOptions,
        listener: UIListener,
    ) -> Option<UIListenerId> {
        if listener.instance != self.ctx.ui_listener_instance() {
            return None;
        }
        drop(self.ctx.resource_mut::<UIPresentationCommands>()?);
        let table = Arc::clone(&self.ctx.ui_listener_table()?.0);
        let world = self.ctx.ui_world_ref();
        if !canvas_owns_element(world, self.canvas, element) {
            return None;
        }
        let id = execute_add_listener(world, element, event_id, phase, options)?;
        table.lock().insert(id, listener);
        Some(id)
    }

    /// Remove `listener` from `element` when it was registered through this canvas.
    pub fn remove_event_listener(&mut self, element: UIElementId, listener: UIListenerId) -> bool {
        let Some(commands) = self.ctx.resource_mut::<UIPresentationCommands>() else {
            return false;
        };
        drop(commands);
        let Some(table) = self.ctx.ui_listener_table().map(|table| Arc::clone(&table.0)) else {
            return false;
        };
        let world = self.ctx.ui_world_ref();
        if !canvas_owns_listener(world, self.canvas, element, UIListenerHostKind::Rust, listener) {
            return false;
        }
        let removed = execute_remove_listener(world, element, listener);
        if removed {
            table.lock().remove(&listener);
        }
        removed
    }
}

fn execute_add_listener(
    world: &World,
    element: UIElementId,
    event_id: UIEventId,
    phase: UIEventPhase,
    options: UIListenerOptions,
) -> Option<UIListenerId> {
    let command = UIPresentationCommand::new(UIPresentationCommandData::AddEventListener(UICommandListener {
        command: UICommandId::new(1),
        element,
        listener: UIListenerId::default(),
        event: event_id,
        phase,
        host: UIListenerHostKind::Rust,
        options,
    }));
    match execute_single_command(world, command)? {
        UICommandResultValueData::Listener(id) if id.value() != 0 => Some(id),
        _ => None,
    }
}

fn execute_remove_listener(world: &World, element: UIElementId, listener: UIListenerId) -> bool {
    let command = UIPresentationCommand::new(UIPresentationCommandData::RemoveEventListener(UICommandListenerId {
        command: UICommandId::new(1),
        element,
        listener,
        host: UIListenerHostKind::Rust,
    }));
    matches!(
        execute_single_command(world, command),
        Some(UICommandResultValueData::Boolean(value)) if value.get()
    )
}

fn execute_single_command(world: &World, command: UIPresentationCommand) -> Option<UICommandResultValueData> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
    let commands = writer.push_list(&[command]).ok()?;
    let request = writer
        .finish(&UICommandBatch {
            producing_frame: 0,
            commands,
        })
        .ok()?;
    let response = execute_presentation_message(world, &request).ok()?;
    let message = UIMessage::parse(&response).ok()?;
    let root: UIDirectResult = message.root().ok()?;
    let result = message.element(root.results, 0).ok()?;
    if result.error.is_present() {
        return None;
    }
    result.value.data().ok()
}

#[derive(Default)]
pub(crate) struct ListenerTable(Arc<Mutex<BTreeMap<UIListenerId, UIListener>>>);

impl Resource for ListenerTable {}

struct RustListenerHost(Arc<NativeScriptRegistry>);

impl UIListenerHost for RustListenerHost {
    fn dispatch(&self, world: &mut World, calls: &[UIListenerCall<'_>], outcome: &mut UIDispatchOutcome) {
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
            let Some(mut event) = UIEvent::new(world, call, outcome) else {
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

    fn remove(&self, world: &mut World, listener: UIListenerId) {
        if let Some(table) = world.get_resource::<ListenerTable>() {
            table.0.lock().remove(&listener);
        }
    }
}

/// Register the Rust listener host for the linked script image.
pub fn install_ui_listener_host(world: &mut World, registry: Arc<NativeScriptRegistry>) {
    world.insert_resource(ListenerTable::default());
    if world.get_resource::<UIListenerHosts>().is_none() {
        world.insert_resource(UIListenerHosts::default());
    }
    world
        .get_resource_mut::<UIListenerHosts>()
        .expect("UI listener hosts")
        .set(UIListenerHostKind::Rust, RustListenerHost(registry));
}
