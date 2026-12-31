//! Bound callbacks for synchronous DOM UI event dispatch.

use alloc::sync::Arc;

use acacia_ecs::World;
use acacia_ui_api::engine::{event_for_listener_call, ui_listener, write_event_dispatch_outcome};
use acacia_ui_api::{UIDispatchOutcome, UIEvent, UIListener, UIListenerCall, UIListenerCallback, UIListenerHostKind};

use crate::bound::{BoundCallback, BoundCallbackOutcome};
use crate::ctx::ScriptCtx;

/// Bind a method on the script instance owning `ctx` into an opaque DOM
/// [`UIListener`] suitable for `Element::add_event_listener`.
pub(crate) fn bind_dom_listener<S: 'static>(
    ctx: &ScriptCtx<'_>,
    method: fn(&mut S, &mut UIEvent, &mut ScriptCtx<'_>),
) -> UIListener {
    let callback = BoundCallback::<UIEvent>::bind::<S, _>(ctx, "UI event listener", move |script, ctx, event| {
        method(script, event, ctx);
    })
    .expect("UI listeners require a running, attached script instance");
    ui_listener(Arc::new(DomScriptListener { callback }))
}

struct DomScriptListener {
    callback: BoundCallback<UIEvent>,
}

impl UIListenerCallback for DomScriptListener {
    fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        if !self.callback.is_enabled(world) {
            return;
        }
        let mut event = event_for_listener_call(&call, outcome);
        if self.callback.invoke(world, &mut event) != BoundCallbackOutcome::Detached {
            write_event_dispatch_outcome(&event, outcome);
        }
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Rust
    }

    fn owner_instance(&self) -> Option<u64> {
        Some(self.callback.attachment_identity())
    }
}
