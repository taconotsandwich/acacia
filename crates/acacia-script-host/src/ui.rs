//! Bound callbacks for synchronous DOM UI event dispatch.

use alloc::sync::Arc;
use core::any::Any;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_ui_api::engine::{event_for_listener_call, ui_listener, write_event_dispatch_outcome};
use acacia_ui_api::{UIDispatchOutcome, UIEvent, UIListener, UIListenerCall, UIListenerCallback, UIListenerHostKind};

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

/// The linked script image whose methods Rust UI listeners call.
pub(crate) struct UIListenerScripts(Arc<NativeScriptRegistry>);

impl Resource for UIListenerScripts {}

/// Bind a method on the script instance owning `ctx` into an opaque DOM
/// [`UIListener`] suitable for `Element::add_event_listener`.
pub(crate) fn bind_dom_listener<S: 'static>(
    ctx: &ScriptCtx<'_>,
    method: fn(&mut S, &mut UIEvent, &mut ScriptCtx<'_>),
) -> UIListener {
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
    ui_listener(Arc::new(DomScriptListener { instance, callback }))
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
        let mut event = event_for_listener_call(&call, outcome);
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
        write_event_dispatch_outcome(&event, outcome);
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
