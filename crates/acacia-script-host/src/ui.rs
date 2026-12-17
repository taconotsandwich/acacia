//! Bound callbacks for synchronous UI dispatch.

use alloc::sync::Arc;
use core::any::Any;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_ui_api::{
    UICommandId, UICommandListener, UICommandListenerId, UICommandResultValueData, UIDirectResult, UIDispatchOutcome,
    UIElementId, UIEventId, UIEventPhase, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerId,
    UIListenerOptions, UIMessage, UIMessageRootKind, UIMessageWriter, UIPresentationCommand, UIPresentationCommandData,
    UIPresentationCommands as UICommandBatch,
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
    /// The listener's slot on the element owns it from then on.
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
        let registry = Arc::clone(&self.ctx.ui_listener_scripts()?.0);
        let world = self.ctx.ui_world_ref();
        if !canvas_owns_element(world, self.canvas, element) {
            return None;
        }
        let command = UIPresentationCommand::new(UIPresentationCommandData::AddEventListener(UICommandListener {
            command: UICommandId::new(1),
            element,
            callback: 0,
            event: event_id,
            phase,
            options,
        }));
        let mut callback: Option<Arc<dyn UIListenerCallback>> = Some(Arc::new(ScriptListener { listener, registry }));
        match execute_single_command(world, command, &mut |_| callback.take())? {
            UICommandResultValueData::Listener(id) if id.value() != 0 => Some(id),
            _ => None,
        }
    }

    /// Remove `listener` from `element` when it is a listener on this canvas.
    pub fn remove_event_listener(&mut self, element: UIElementId, listener: UIListenerId) -> bool {
        let Some(commands) = self.ctx.resource_mut::<UIPresentationCommands>() else {
            return false;
        };
        drop(commands);
        let world = self.ctx.ui_world_ref();
        if !canvas_owns_listener(world, self.canvas, element, listener) {
            return false;
        }
        let command = UIPresentationCommand::new(UIPresentationCommandData::RemoveEventListener(UICommandListenerId {
            command: UICommandId::new(1),
            element,
            listener,
        }));
        matches!(
            execute_single_command(world, command, &mut |_| None),
            Some(UICommandResultValueData::Boolean(value)) if value.get()
        )
    }
}

fn execute_single_command(
    world: &World,
    command: UIPresentationCommand,
    callbacks: &mut dyn FnMut(u64) -> Option<Arc<dyn UIListenerCallback>>,
) -> Option<UICommandResultValueData> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::PresentationCommands);
    let commands = writer.push_list(&[command]).ok()?;
    let request = writer
        .finish(&UICommandBatch {
            producing_frame: 0,
            commands,
        })
        .ok()?;
    let response = execute_presentation_message(world, &request, callbacks).ok()?;
    let message = UIMessage::parse(&response).ok()?;
    let root: UIDirectResult = message.root().ok()?;
    let result = message.element(root.results, 0).ok()?;
    if result.error.is_present() {
        return None;
    }
    result.value.data().ok()
}

/// The linked script image whose methods Rust UI listeners call.
pub(crate) struct UIListenerScripts(Arc<NativeScriptRegistry>);

impl Resource for UIListenerScripts {}

/// A Rust script's listener, as the slot on its element owns it.
struct ScriptListener {
    listener: UIListener,
    registry: Arc<NativeScriptRegistry>,
}

impl UIListenerCallback for ScriptListener {
    fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        let instance = self.listener.instance;
        // An attached instance that is disabled keeps its listeners, which wait
        // until it is enabled again. Teardown removes a detached instance's
        // listeners, but not while a UI extension or an element image holds
        // the document store out of the world; the identity keeps those from
        // calling a script attached to the entity later.
        let live = world.get_resource::<NativeScriptStates>().is_some_and(|states| {
            states.attachment_identity(instance.entity, instance.component) == Some(instance.identity)
                && states.is_lifecycle_active(instance.entity, instance.component)
        });
        if !live {
            return;
        }
        let Some(entry) = self
            .registry
            .iter()
            .find(|entry| entry.component_type_id() == Some(instance.component))
        else {
            return;
        };
        let Some(mut event) = UIEvent::new(world, call, outcome) else {
            return;
        };
        let callback = &self.listener.callback;
        invoke_instance_callback(
            world,
            &self.registry,
            instance.entity,
            instance.component,
            entry.name().as_str(),
            "UI event listener",
            |instance, ctx| callback(instance, &mut event, ctx),
        );
        ui_script_command_system(world);
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Rust
    }

    fn owner_instance(&self) -> Option<u64> {
        Some(self.listener.instance.identity)
    }
}

/// Let Rust script UI listeners call into the linked script image.
pub fn install_ui_listener_host(world: &mut World, registry: Arc<NativeScriptRegistry>) {
    world.insert_resource(UIListenerScripts(registry));
}
