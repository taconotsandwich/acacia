//! Listener registration and dispatch across language hosts.

use crate::UIBool;

crate::abi_enum! {
    /// Language host that owns a listener's callable.
    pub enum UIListenerHostKind {
        Rust = 0,
        Managed = 1,
    }
}

crate::abi_record! {
    /// Phase and lifetime of a listener.
    pub struct UIListenerOptions {
        pub capture: UIBool,
        pub passive: UIBool,
        pub once: UIBool,
    }
}

#[cfg(feature = "ecs")]
mod host {
    use std::sync::Arc;

    use acacia_ecs::{Resource, World};

    use crate::{UIActionEvent, UIListenerHostKind, UIListenerId, UIListenerOptions};

    /// The callable and action record for a delivery on a frozen event path.
    #[derive(Clone, Copy)]
    pub struct UIListenerCall<'a> {
        pub listener: UIListenerId,
        pub options: UIListenerOptions,
        pub action: UIActionEvent,
        pub arena: &'a [u8],
    }

    /// Effects of the listeners already called for the event.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UIDispatchOutcome {
        pub default_prevented: bool,
        pub propagation_stopped: bool,
        pub immediate_propagation_stopped: bool,
    }

    /// Calls listeners owned by one language host.
    pub trait UIListenerHost: Send + Sync {
        /// Invoke consecutive listeners at one node, stopping on an immediate stop.
        fn dispatch(&self, world: &mut World, calls: &[UIListenerCall<'_>], outcome: &mut UIDispatchOutcome);

        /// Release a callable when its registration is removed.
        fn remove(&self, world: &mut World, listener: UIListenerId);
    }

    /// Language hosts keyed by the kind named in listener registrations.
    #[derive(Default)]
    pub struct UIListenerHosts {
        hosts: [Option<Arc<dyn UIListenerHost>>; 2],
    }

    impl Resource for UIListenerHosts {}

    impl UIListenerHosts {
        pub fn set(&mut self, kind: UIListenerHostKind, host: impl UIListenerHost + 'static) {
            self.hosts[kind as usize] = Some(Arc::new(host));
        }

        /// Clone the host handle so the caller can release its world borrow before dispatch.
        pub fn get(&self, kind: UIListenerHostKind) -> Option<Arc<dyn UIListenerHost>> {
            self.hosts[kind as usize].clone()
        }
    }
}

#[cfg(feature = "ecs")]
pub use host::{UIDispatchOutcome, UIListenerCall, UIListenerHost, UIListenerHosts};
