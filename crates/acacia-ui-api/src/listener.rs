//! Listener registration and dispatch across language hosts.

use crate::UiBool;

crate::abi_enum! {
    /// Language host that owns a listener's callable.
    pub enum UiListenerHostKind {
        Rust = 0,
        Managed = 1,
    }
}

crate::abi_record! {
    /// Phase and lifetime of a listener.
    pub struct UiListenerOptions {
        pub capture: UiBool,
        pub passive: UiBool,
        pub once: UiBool,
    }
}

#[cfg(feature = "ecs")]
mod host {
    use std::sync::Arc;

    use acacia_ecs::{Resource, World};

    use crate::{UiActionEvent, UiListenerHostKind, UiListenerId, UiListenerOptions};

    /// The callable and action record for a delivery on a frozen event path.
    #[derive(Clone, Copy)]
    pub struct UiListenerCall<'a> {
        pub listener: UiListenerId,
        pub options: UiListenerOptions,
        pub action: UiActionEvent,
        pub arena: &'a [u8],
    }

    /// Effects of the listeners already called for the event.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UiDispatchOutcome {
        pub default_prevented: bool,
        pub propagation_stopped: bool,
        pub immediate_propagation_stopped: bool,
    }

    /// Calls listeners owned by one language host.
    pub trait UiListenerHost: Send + Sync {
        /// Invoke consecutive listeners at one node, stopping on an immediate stop.
        fn dispatch(&self, world: &mut World, calls: &[UiListenerCall<'_>], outcome: &mut UiDispatchOutcome);

        /// Release a callable when its registration is removed.
        fn remove(&self, world: &mut World, listener: UiListenerId);
    }

    /// Language hosts keyed by the kind named in listener registrations.
    #[derive(Default)]
    pub struct UiListenerHosts {
        hosts: [Option<Arc<dyn UiListenerHost>>; 2],
    }

    impl Resource for UiListenerHosts {}

    impl UiListenerHosts {
        pub fn set(&mut self, kind: UiListenerHostKind, host: impl UiListenerHost + 'static) {
            self.hosts[kind as usize] = Some(Arc::new(host));
        }

        /// Clone the host handle so the caller can release its world borrow before dispatch.
        pub fn get(&self, kind: UiListenerHostKind) -> Option<Arc<dyn UiListenerHost>> {
            self.hosts[kind as usize].clone()
        }
    }
}

#[cfg(feature = "ecs")]
pub use host::{UiDispatchOutcome, UiListenerCall, UiListenerHost, UiListenerHosts};
