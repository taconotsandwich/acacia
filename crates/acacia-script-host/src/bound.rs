//! A method of a script instance bound once, for a package to keep and call
//! later: what a C# subscription holds as a delegate.
//!
//! The keeper owns the [`BoundCallback`]. The callback names the attachment
//! that bound it, so it is never called on another instance, and the keeper
//! drops the ones whose attachment is gone.

use alloc::sync::Arc;
use core::any::Any;

use acacia_ecs::{ComponentTypeId, Entity, Resource, World};
use acacia_scripting_core::ScriptTypeId;

use crate::ctx::ScriptCtx;
use crate::lifecycle::NativeScriptStates;
use crate::methods::invoke_instance_callback;
use crate::registry::NativeScriptRegistry;
use crate::registry::records::CallbackStatus;

type Call<A> = dyn Fn(&mut dyn Any, &mut ScriptCtx<'_>, &mut A) -> CallbackStatus + Send + Sync;

/// One script attachment: the instance a [`BoundCallback`] calls into.
#[derive(Clone, Copy)]
pub(crate) struct BoundInstance {
    pub(crate) entity: Entity,
    pub(crate) script: ScriptTypeId,
    pub(crate) component: ComponentTypeId,
    pub(crate) identity: u64,
}

/// The linked script image bound callbacks call into.
struct BoundCallbackScripts(Arc<NativeScriptRegistry>);

impl Resource for BoundCallbackScripts {}

/// Let bound callbacks in `world` call into the scripts of `registry`.
pub fn install_bound_callback_host(world: &mut World, registry: Arc<NativeScriptRegistry>) {
    world.insert_resource(BoundCallbackScripts(registry));
}

/// Take back what [`install_bound_callback_host`] installed.
#[cfg(all(feature = "std", feature = "test-harness"))]
pub(crate) fn remove_bound_callback_host(world: &mut World) {
    world.remove_resource::<BoundCallbackScripts>();
}

/// What [`BoundCallback::invoke`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundCallbackOutcome {
    /// The method ran to its end.
    Completed,
    /// The method panicked; the fault is reported as any script fault is.
    Faulted,
    /// The attachment that bound the method is gone, or the world has no
    /// script host: nothing ran.
    Detached,
}

/// A method of one script attachment, called with an `&mut A`.
pub struct BoundCallback<A> {
    instance: BoundInstance,
    operation: &'static str,
    call: Arc<Call<A>>,
}

impl<A> Clone for BoundCallback<A> {
    fn clone(&self) -> Self {
        Self {
            instance: self.instance,
            operation: self.operation,
            call: Arc::clone(&self.call),
        }
    }
}

impl<A: 'static> BoundCallback<A> {
    /// Bind `call` to the script instance `ctx` runs, whose type is `S`.
    /// `None` when `ctx` runs no attached script instance. `operation` names
    /// the call in a fault report.
    pub fn bind<S, F>(ctx: &ScriptCtx<'_>, operation: &'static str, call: F) -> Option<Self>
    where
        S: 'static,
        F: Fn(&mut S, &mut ScriptCtx<'_>, &mut A) + Send + Sync + 'static,
    {
        let instance = ctx.bound_instance()?;
        let call: Arc<Call<A>> = Arc::new(move |instance, ctx, argument| {
            let invoke = || {
                call(
                    instance
                        .downcast_mut::<S>()
                        .expect("a bound callback runs on the script type that bound it"),
                    ctx,
                    argument,
                );
            };
            #[cfg(feature = "plugin")]
            let completed = acacia_dylib::guard_entry_point(operation, invoke).is_ok();
            #[cfg(not(feature = "plugin"))]
            let completed =
                acacia_core::__private::panic::catch_unwind(acacia_core::__private::panic::AssertUnwindSafe(invoke))
                    .is_ok();
            if completed {
                CallbackStatus::OK
            } else {
                CallbackStatus::FAULT
            }
        });
        Some(Self {
            instance,
            operation,
            call,
        })
    }

    /// The identity of the attachment that bound this callback.
    pub fn attachment_identity(&self) -> u64 {
        self.instance.identity
    }

    /// Whether the attachment that bound this callback still exists in `world`.
    pub fn is_attached(&self, world: &World) -> bool {
        world
            .get_resource::<NativeScriptStates>()
            .is_some_and(|states| self.is_attached_in(&states))
    }

    fn is_attached_in(&self, states: &NativeScriptStates) -> bool {
        states.attachment_identity(self.instance.entity, self.instance.component) == Some(self.instance.identity)
    }

    /// [`is_attached`](Self::is_attached), and the instance is enabled.
    pub fn is_enabled(&self, world: &World) -> bool {
        world.get_resource::<NativeScriptStates>().is_some_and(|states| {
            self.is_attached_in(&states) && states.is_lifecycle_active(self.instance.entity, self.instance.component)
        })
    }

    /// Call the method with `argument`, on the game thread: it gets its
    /// instance and the context an exclusive callback gets, and the commands
    /// it queues are applied as a callback's are.
    pub fn invoke(&self, world: &mut World, argument: &mut A) -> BoundCallbackOutcome {
        if !self.is_attached(world) {
            return BoundCallbackOutcome::Detached;
        }
        let Some(registry) = world
            .get_resource::<BoundCallbackScripts>()
            .map(|scripts| Arc::clone(&scripts.0))
        else {
            return BoundCallbackOutcome::Detached;
        };
        let Some(entry) = registry.get(self.instance.script) else {
            return BoundCallbackOutcome::Detached;
        };
        let call = &self.call;
        let completed = invoke_instance_callback(
            world,
            &registry,
            self.instance.entity,
            self.instance.component,
            entry.name().as_str(),
            self.operation,
            |instance, ctx| call(instance, ctx, argument),
        );
        if completed {
            BoundCallbackOutcome::Completed
        } else {
            BoundCallbackOutcome::Faulted
        }
    }
}
