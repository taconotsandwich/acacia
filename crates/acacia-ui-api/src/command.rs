//! Presentation commands and their results.

mod collection_focus;
mod draw;
mod manifest;
mod text;
mod tree;
pub use collection_focus::UICommandCollectionFocus;
pub use draw::{UICommandDrawList, UIDrawKind, UIDrawRecord};
pub use text::UICommandTargetText;
pub use tree::{UICommandTreeKey, UICommandTreeKeyFlag};
mod query;
pub use query::{
    UICommandCanvas, UICommandCollection, UICommandFindAll, UICommandFindElement, UICommandFindItem, UICommandStateName,
};

pub use manifest::{
    UICommandBinding, UICommandBindingUpdates, UICommandBindingValue, UICommandCollectionChanges,
    UICommandCollectionRecords, UICommandHitTest, UICommandListener, UICommandListenerId, UICommandPopupAnchor,
    UICommandTarget, UICommandTargetClass, UICommandTargetProperty, UICommandTargetScroll, UICommandTargetState,
    UICommandTargetStateFlag, UICommandTargetValue, UICommandWindow, UICommandWindowDirection, UIPresentationCommand,
    UIPresentationCommandData, UIPresentationCommandKind,
};

use crate::abi::{AbiDecodeError, AbiPayload8, UIBool};
use crate::arena::UISliceRef;
use crate::binding::UIBindingReadback;
use crate::geometry::UIPresentationHit;
use crate::ids::{UICommandId, UIElementId};
use crate::option::UIOptionCommandError;
use crate::style::UIPropertyValue;
use crate::value::UIValue;

crate::abi_enum! {
    /// Why a presentation command was refused.
    ///
    /// This is a closed set: a refusal is always one of these, never a string.
    pub enum UICommandError {
        /// No mounted element has that identity.
        UnknownElement = 0,
        /// The slot was reused by a later mount.
        StaleGeneration = 1,
        /// The target does not accept a value of that kind.
        WrongValueKind = 2,
        /// The property is not writable from a presentation surface.
        PropertyNotWritable = 3,
        /// The command would have mutated authored topology.
        TopologyMutation = 4,
        /// The whole transaction was rejected and nothing was applied.
        TransactionRejected = 5,
        /// No property has that identifier.
        UnknownProperty = 6,
        /// The property cannot be read from a presentation surface.
        PropertyNotReadable = 7,
    }
}

crate::abi_union! {
    /// What a presentation command produced.
    pub struct UICommandResultValue {
        /// Which result a [`UICommandResultValue`] carries.
        kind: UICommandResultValueKind,
        /// Decoded result of a [`UICommandResultValue`].
        data: UICommandResultValueData,
        payload: AbiPayload8<112>,
        variants {
            /// The command produced nothing.
            None = 0,
            /// A runtime value.
            Value = 1 (value: UIValue),
            /// An element identity.
            Element = 2 (element: UIElementId),
            /// A boolean.
            Boolean = 3 (value: UIBool),
            /// A binding readback.
            Binding = 4 (readback: UIBindingReadback),
            /// A hit-test result.
            HitTest = 5 (hit: UIPresentationHit),
            State = 6 (state: crate::UIStateId),
            DocumentInstance = 7 (document: crate::UIDocumentInstanceId),
            /// The value of one property.
            Property = 8 (value: UIPropertyValue),
            /// Element identities in document order.
            Elements = 9 (elements: UISliceRef<UIElementId>),
            /// A listener identity minted by the engine.
            Listener = 10 (listener: crate::UIListenerId),
        }
    }
}

impl UICommandResultValue {
    /// The empty result.
    pub fn none() -> Self {
        Self::new(UICommandResultValueData::None)
    }
}

crate::abi_record! {
    /// The outcome of one presentation command.
    ///
    /// A refused command carries its error and no value; a served command
    /// carries no error.
    pub struct UICommandResult {
        /// Command this result answers.
        pub command: UICommandId,
        /// Why the command was refused, when it was.
        pub error: UIOptionCommandError,
        /// What the command produced.
        pub value: UICommandResultValue,
    }
    validate(this) {
        if this.error.is_present() && this.value.kind() != UICommandResultValueKind::None {
            return Err(AbiDecodeError::OutOfRange {
                record: "UICommandResult",
                field: "value",
            });
        }
    }
}

impl UICommandResult {
    /// A served command's result.
    pub fn served(command: UICommandId, value: UICommandResultValue) -> Self {
        Self {
            command,
            error: UIOptionCommandError::none(),
            value,
        }
    }

    /// A refused command's result.
    pub fn refused(command: UICommandId, error: UICommandError) -> Self {
        Self {
            command,
            error: UIOptionCommandError::some(error),
            value: UICommandResultValue::none(),
        }
    }
}

crate::abi_record! {
    /// An ordered batch of presentation commands produced by one frame.
    pub struct UIPresentationCommands {
        /// Frame that produced the batch.
        pub producing_frame: u64,
        /// Commands in the owning message arena.
        pub commands: UISliceRef<UIPresentationCommand>,
    }
}

crate::abi_record! {
    /// The results of one direct call on a presentation handle.
    pub struct UIDirectResult {
        /// Results in the owning message arena.
        pub results: UISliceRef<UICommandResult>,
    }
}

#[cfg(test)]
#[path = "tests/command/mod.rs"]
mod tests;
