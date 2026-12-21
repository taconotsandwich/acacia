//! Bound callbacks for synchronous UI dispatch.

use alloc::sync::Arc;
use core::any::Any;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_ui_api::{
    UIDispatchOutcome, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerId, UIListenerOptions,
};
use acacia_ui_script::{
    UIEvent, UIPresentationCommands, add_canvas_event_listener, canvas_owns_element, canvas_owns_listener,
    remove_canvas_event_listener, ui_script_command_system,
};

use crate::lifecycle::NativeScriptStates;
use crate::methods::invoke_instance_callback;
use crate::registry::records::CallbackStatus;
use crate::{ctx::ScriptCtx, registry::NativeScriptRegistry};

type Callback = dyn Fn(&mut dyn Any, &mut UIEvent, &mut ScriptCtx<'_>) -> CallbackStatus + Send + Sync;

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
    pub fn method<S: 'static>(ctx: &ScriptCtx<'_>, method: fn(&mut S, &mut UIEvent, &mut ScriptCtx<'_>)) -> Self {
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

    /// Register `listener` on `element` for DOM `event_type` when `element`
    /// belongs to this canvas. The listener's slot owns it from then on.
    pub fn add_event_listener(
        &mut self,
        element: Entity,
        event_type: &str,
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
        let callback: Arc<dyn UIListenerCallback> = Arc::new(ScriptListener { listener, registry });
        add_canvas_event_listener(world, self.canvas, element, event_type, options, callback)
    }

    /// Remove `listener` from `element` when it is a listener on this canvas.
    pub fn remove_event_listener(&mut self, element: Entity, listener: UIListenerId) -> bool {
        let Some(commands) = self.ctx.resource_mut::<UIPresentationCommands>() else {
            return false;
        };
        drop(commands);
        let world = self.ctx.ui_world_ref();
        if !canvas_owns_listener(world, self.canvas, element, listener) {
            return false;
        }
        remove_canvas_event_listener(world, self.canvas, element, listener)
    }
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
        let Ok(mut event) = UIEvent::from_listener_call(&call, outcome) else {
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
        event.write_dispatch_outcome(outcome);
        ui_script_command_system(world);
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Rust
    }

    fn owner_instance(&self) -> Option<u64> {
        Some(self.listener.instance.identity)
    }
}

/// Bind a method on the script instance owning `ctx` into an opaque DOM
/// [`acacia_ui_api::UIListener`] suitable for `Element::add_event_listener`.
pub(crate) fn bind_dom_listener<S: 'static>(
    ctx: &ScriptCtx<'_>,
    method: fn(&mut S, &mut UIEvent, &mut ScriptCtx<'_>),
) -> acacia_ui_api::UIListener {
    let instance = ctx.ui_listener_instance();
    let callback: Arc<Callback> = Arc::new(move |instance, event, ctx| {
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
        let completed = acacia_core::__private::panic::catch_unwind(core::panic::AssertUnwindSafe(invoke)).is_ok();
        if completed {
            CallbackStatus::OK
        } else {
            CallbackStatus::FAULT
        }
    });
    acacia_ui_api::engine::ui_listener(Arc::new(DomScriptListener { instance, callback }))
}

struct DomScriptListener {
    instance: ListenerInstance,
    callback: Arc<Callback>,
}

impl UIListenerCallback for DomScriptListener {
    fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        let instance = self.instance;
        let live = world.get_resource::<NativeScriptStates>().is_some_and(|states| {
            states.attachment_identity(instance.entity, instance.component) == Some(instance.identity)
                && states.is_lifecycle_active(instance.entity, instance.component)
        });
        if !live {
            return;
        }
        let Some(registry) = world.get_resource::<UIListenerScripts>().map(|s| Arc::clone(&s.0)) else {
            return;
        };
        let Some(entry) = registry
            .iter()
            .find(|entry| entry.component_type_id() == Some(instance.component))
        else {
            return;
        };
        let Ok(mut event) = UIEvent::from_listener_call(&call, outcome) else {
            return;
        };
        let callback = &self.callback;
        invoke_instance_callback(
            world,
            &registry,
            instance.entity,
            instance.component,
            entry.name().as_str(),
            "UI event listener",
            |instance, ctx| callback(instance, &mut event, ctx),
        );
        event.write_dispatch_outcome(outcome);
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Rust
    }

    fn owner_instance(&self) -> Option<u64> {
        Some(self.instance.identity)
    }
}

/// Let Rust script UI listeners call into the linked script image.
pub fn install_ui_listener_host(world: &mut World, registry: Arc<NativeScriptRegistry>) {
    world.insert_resource(UIListenerScripts(registry));
}
