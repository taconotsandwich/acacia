//! Listener registration and the callables a listener slot owns.

ui_enum! {
    /// Who owns a listener's callable: a Rust script, managed code, or the
    /// engine itself.
    pub enum UIListenerHostKind {
        Rust = 0,
        Managed = 1,
        Engine = 2,
    }
}

/// Phase and lifetime of a DOM event listener.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct UIListenerOptions {
    pub capture: bool,
    pub passive: bool,
    pub once: bool,
}

impl UIListenerOptions {
    /// Replaces [`Self::capture`].
    pub fn with_capture(mut self, capture: bool) -> Self {
        self.capture = capture;
        self
    }

    /// Replaces [`Self::passive`].
    pub fn with_passive(mut self, passive: bool) -> Self {
        self.passive = passive;
        self
    }

    /// Replaces [`Self::once`].
    pub fn with_once(mut self, once: bool) -> Self {
        self.once = once;
        self
    }
}

#[cfg(feature = "ecs")]
mod callback {
    use std::sync::Arc;

    use acacia_core::Entity;
    use acacia_ecs::World;

    use crate::{UIEvent, UIListenerHostKind, UIListenerOptions};

    /// An opaque UI event listener registered on a DOM element.
    #[derive(Clone)]
    pub struct UIListener {
        pub(crate) inner: Arc<dyn UIListenerCallback>,
    }

    impl core::fmt::Debug for UIListener {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.debug_struct("UIListener")
                .field("owner", &self.inner.owner())
                .finish()
        }
    }

    /// The canvas, options, and DOM event for one synchronous listener delivery.
    #[derive(Clone, Copy)]
    pub struct UIListenerCall<'a> {
        pub canvas: Entity,
        pub options: UIListenerOptions,
        pub event: &'a UIEvent,
    }

    /// Effects of the listeners already called for the event.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UIDispatchOutcome {
        pub default_prevented: bool,
        pub propagation_stopped: bool,
        pub immediate_propagation_stopped: bool,
    }

    /// The callable a listener slot owns.
    pub trait UIListenerCallback: Send + Sync {
        /// Run the listener for one delivery, with no UI resource borrowed.
        fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome);

        /// Who owns the callable.
        fn owner(&self) -> UIListenerHostKind;

        /// The owner's instance the callable belongs to, when the owner keeps
        /// instances: the attachment identity of a Rust script.
        fn owner_instance(&self) -> Option<u64> {
            None
        }
    }
}

#[cfg(feature = "ecs")]
pub use callback::{UIDispatchOutcome, UIListener, UIListenerCall, UIListenerCallback};
