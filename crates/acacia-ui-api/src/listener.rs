//! Listener registration and the callables a listener slot owns.

use crate::UIBool;

crate::abi_enum! {
    /// Who owns a listener's callable: a Rust script, managed code, or the
    /// engine itself.
    pub enum UIListenerHostKind {
        Rust = 0,
        Managed = 1,
        Engine = 2,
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
mod callback {
    use std::sync::Arc;

    use acacia_core::Entity;
    use acacia_ecs::World;

    use crate::{UIEventRecord, UIListenerHostKind, UIListenerOptions};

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

    /// The canvas, options and wire event record for one delivery on a frozen event path.
    #[derive(Clone, Copy)]
    pub struct UIListenerCall<'a> {
        pub canvas: Entity,
        pub options: UIListenerOptions,
        pub action: UIEventRecord,
        pub arena: &'a [u8],
        pub synthetic: Option<&'a crate::UIEvent>,
    }

    /// Effects of the listeners already called for the event.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UIDispatchOutcome {
        pub default_prevented: bool,
        pub propagation_stopped: bool,
        pub immediate_propagation_stopped: bool,
    }

    /// The callable a listener slot owns.
    ///
    /// The slot on its node holds it, so dropping the slot releases it: by
    /// removal, a `once` delivery, its node leaving the tree, document
    /// replacement or the canvas unmounting. A call in flight holds its own
    /// reference, so a listener that removes itself finishes first.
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
