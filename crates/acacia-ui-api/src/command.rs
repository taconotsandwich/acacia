//! Presentation commands and their results.

mod collection_focus;
mod draw;
mod manifest;
mod text;
mod tree;
pub use collection_focus::UiCommandCollectionFocus;
pub use draw::{UiCommandDrawList, UiDrawKind, UiDrawRecord};
pub use text::UiCommandTargetText;
pub use tree::{UiCommandTreeKey, UiCommandTreeKeyFlag};
mod query;
pub use query::{
    UiCommandCanvas, UiCommandCollection, UiCommandFindAll, UiCommandFindElement, UiCommandFindItem, UiCommandStateName,
};

pub use manifest::{
    UiCommandBinding, UiCommandBindingUpdates, UiCommandBindingValue, UiCommandCollectionChanges,
    UiCommandCollectionRecords, UiCommandHitTest, UiCommandListener, UiCommandListenerId, UiCommandPopupAnchor,
    UiCommandTarget, UiCommandTargetClass, UiCommandTargetProperty, UiCommandTargetScroll, UiCommandTargetState,
    UiCommandTargetStateFlag, UiCommandTargetValue, UiCommandWindow, UiCommandWindowDirection, UiPresentationCommand,
    UiPresentationCommandData, UiPresentationCommandKind,
};

use crate::abi::{AbiDecodeError, AbiPayload8, UiBool};
use crate::arena::UiSliceRef;
use crate::binding::UiBindingReadback;
use crate::geometry::UiHitTestResult;
use crate::ids::{UiCommandId, UiElementId};
use crate::option::UiOptionCommandError;
use crate::style::UiPropertyValue;
use crate::value::UiValue;

crate::abi_enum! {
    /// Why a presentation command was refused.
    ///
    /// This is a closed set: a refusal is always one of these, never a string.
    pub enum UiCommandError {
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
    pub struct UiCommandResultValue {
        /// Which result a [`UiCommandResultValue`] carries.
        kind: UiCommandResultValueKind,
        /// Decoded result of a [`UiCommandResultValue`].
        data: UiCommandResultValueData,
        payload: AbiPayload8<112>,
        variants {
            /// The command produced nothing.
            None = 0,
            /// A runtime value.
            Value = 1 (value: UiValue),
            /// An element identity.
            Element = 2 (element: UiElementId),
            /// A boolean.
            Boolean = 3 (value: UiBool),
            /// A binding readback.
            Binding = 4 (readback: UiBindingReadback),
            /// A hit-test result.
            HitTest = 5 (hit: UiHitTestResult),
            State = 6 (state: crate::UiStateId),
            DocumentInstance = 7 (document: crate::UiDocumentInstanceId),
            /// The value of one property.
            Property = 8 (value: UiPropertyValue),
            /// Element identities in document order.
            Elements = 9 (elements: UiSliceRef<UiElementId>),
            /// A listener identity minted by the engine.
            Listener = 10 (listener: crate::UiListenerId),
        }
    }
}

impl UiCommandResultValue {
    /// The empty result.
    pub fn none() -> Self {
        Self::new(UiCommandResultValueData::None)
    }
}

crate::abi_record! {
    /// The outcome of one presentation command.
    ///
    /// A refused command carries its error and no value; a served command
    /// carries no error.
    pub struct UiCommandResult {
        /// Command this result answers.
        pub command: UiCommandId,
        /// Why the command was refused, when it was.
        pub error: UiOptionCommandError,
        /// What the command produced.
        pub value: UiCommandResultValue,
    }
    validate(this) {
        if this.error.is_present() && this.value.kind() != UiCommandResultValueKind::None {
            return Err(AbiDecodeError::OutOfRange {
                record: "UiCommandResult",
                field: "value",
            });
        }
    }
}

impl UiCommandResult {
    /// A served command's result.
    pub fn served(command: UiCommandId, value: UiCommandResultValue) -> Self {
        Self {
            command,
            error: UiOptionCommandError::none(),
            value,
        }
    }

    /// A refused command's result.
    pub fn refused(command: UiCommandId, error: UiCommandError) -> Self {
        Self {
            command,
            error: UiOptionCommandError::some(error),
            value: UiCommandResultValue::none(),
        }
    }
}

crate::abi_record! {
    /// An ordered batch of presentation commands produced by one frame.
    pub struct UiPresentationCommands {
        /// Frame that produced the batch.
        pub producing_frame: u64,
        /// Commands in the owning message arena.
        pub commands: UiSliceRef<UiPresentationCommand>,
    }
}

crate::abi_record! {
    /// The results of one direct call on a presentation handle.
    pub struct UiDirectResult {
        /// Results in the owning message arena.
        pub results: UiSliceRef<UiCommandResult>,
    }
}

#[cfg(test)]
#[path = "tests/command/mod.rs"]
mod tests;
