//! The closed presentation command union, generated from the canonical method
//! manifest.
//!
//! Every command carries its own [`UiCommandId`] as its first payload field,
//! so a result can be correlated without decoding the arguments. `ReadActions`
//! is the sole stream read and deliberately has no command variant.

use super::tree::{UiCommandTreeKey, UiCommandTreeKeyFlag};
use super::{
    UiCommandCanvas, UiCommandCollection, UiCommandCollectionFocus, UiCommandDrawList, UiCommandFindAll,
    UiCommandFindElement, UiCommandFindItem, UiCommandStateName, UiCommandTargetText,
};
use crate::abi::{AbiPayload8, AbiRecord, AbiType, UiBool};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::binding::{UiBindingUpdate, UiCollectionChange, UiCollectionRecord};
use crate::ids::{UiBindingId, UiCollectionId, UiCommandId, UiElementId, UiPropertyId, UiStateId};
use crate::navigation::{UiFocusDirection, UiScrollAlignment};
use crate::option::UiOptionElementId;
use crate::style::UiPropertyValue;
use crate::value::UiValue;
use crate::{UiEventId, UiEventPhase, UiListenerHostKind, UiListenerId, UiListenerOptions};

crate::abi_record! {
    /// A command naming only its target element.
    pub struct UiCommandTarget {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
    }
}

crate::abi_record! {
    /// A command reading one custom presentation state.
    pub struct UiCommandTargetState {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Custom state to read.
        pub state: UiStateId,
    }
}

crate::abi_record! {
    /// A command writing one custom presentation state.
    pub struct UiCommandTargetStateFlag {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Custom state to write.
        pub state: UiStateId,
        /// One to set the state, zero to clear it.
        pub enabled: UiBool,
    }
}

crate::abi_record! {
    /// A command toggling one class on its target.
    pub struct UiCommandTargetClass {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Class name in the owning message arena.
        pub class: UiStringRef,
        /// One to add the class, zero to remove it.
        pub enabled: UiBool,
    }
}

crate::abi_record! {
    /// A command writing one property of its target.
    pub struct UiCommandTargetValue {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Property to write.
        pub property: UiPropertyId,
        /// Typed value to write.
        pub value: UiPropertyValue,
    }
}

crate::abi_record! {
    /// A command naming one control property of its target.
    pub struct UiCommandTargetProperty {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Control property the command addresses.
        pub property: UiPropertyId,
    }
}

crate::abi_record! {
    /// A command naming only its target window.
    pub struct UiCommandWindow {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Window the command addresses.
        pub window: u64,
    }
}

crate::abi_record! {
    /// A command moving focus within one window.
    pub struct UiCommandWindowDirection {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Window the command addresses.
        pub window: u64,
        /// Direction focus travels in.
        pub direction: UiFocusDirection,
    }
}

crate::abi_record! {
    /// A command scrolling its target into view.
    pub struct UiCommandTargetScroll {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Alignment along the block axis.
        pub block: UiScrollAlignment,
        /// Alignment along the inline axis.
        pub inline: UiScrollAlignment,
    }
}

crate::abi_record! {
    /// A command opening one popup against an anchor.
    pub struct UiCommandPopupAnchor {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Popup to open.
        pub popup: UiElementId,
        /// Anchor to open against; absent uses the popup's authored anchor.
        pub anchor: UiOptionElementId,
    }
}

crate::abi_record! {
    /// A command writing one binding slot.
    pub struct UiCommandBindingValue {
        /// Identity of this command.
        pub command: UiCommandId,
        pub document_instance: crate::UiDocumentInstanceId,
        /// Binding slot to write.
        pub binding: UiBindingId,
        /// Value to write.
        pub value: UiValue,
    }
}

crate::abi_record! {
    /// A command naming one binding slot.
    pub struct UiCommandBinding {
        /// Identity of this command.
        pub command: UiCommandId,
        pub document_instance: crate::UiDocumentInstanceId,
        /// Binding slot the command addresses.
        pub binding: UiBindingId,
    }
}

crate::abi_record! {
    /// A command writing many binding slots atomically.
    pub struct UiCommandBindingUpdates {
        /// Identity of this command.
        pub command: UiCommandId,
        pub document_instance: crate::UiDocumentInstanceId,
        /// Updates in the owning message arena.
        pub updates: UiSliceRef<UiBindingUpdate>,
    }
}

crate::abi_record! {
    /// A command replacing a collection's whole contents.
    pub struct UiCommandCollectionRecords {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Mounted document instance receiving the replacement.
        pub document_instance: crate::UiDocumentInstanceId,
        /// Collection the command addresses.
        pub collection: UiCollectionId,
        /// Replacement records in the owning message arena.
        pub records: UiSliceRef<UiCollectionRecord>,
    }
}

crate::abi_record! {
    /// A command applying an ordered diff to a collection.
    pub struct UiCommandCollectionChanges {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Mounted document instance receiving the diff.
        pub document_instance: crate::UiDocumentInstanceId,
        /// Collection the command addresses.
        pub collection: UiCollectionId,
        /// Changes in the owning message arena.
        pub changes: UiSliceRef<UiCollectionChange>,
    }
}

crate::abi_record! {
    /// A command hit testing one window point.
    pub struct UiCommandHitTest {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Window the command addresses.
        pub window: u64,
        /// Point to test, horizontal, in logical window coordinates.
        pub window_x: f32,
        /// Point to test, vertical, in logical window coordinates.
        pub window_y: f32,
    }
}

crate::abi_record! {
    /// A command naming one published action by its sequence.
    pub struct UiCommandSequence {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Sequence of the action record the command names.
        pub sequence: u64,
    }
}

crate::abi_record! {
    /// Register one listener for an event on an element.
    pub struct UiCommandListener {
        pub command: UiCommandId,
        pub element: UiElementId,
        pub listener: UiListenerId,
        pub event: UiEventId,
        pub phase: UiEventPhase,
        pub host: UiListenerHostKind,
        pub options: UiListenerOptions,
    }
}

crate::abi_record! {
    /// Remove a listener from an element.
    pub struct UiCommandListenerId {
        pub command: UiCommandId,
        pub element: UiElementId,
        pub listener: UiListenerId,
        pub host: UiListenerHostKind,
    }
}

crate::abi_union! {
    /// One queued presentation command.
    pub struct UiPresentationCommand {
        /// Which presentation method this command is.
        kind: UiPresentationCommandKind,
        /// Decoded command arguments.
        data: UiPresentationCommandData,
        payload: AbiPayload8<144>,
        variants {
            /// Read one control property of the target.
            ReadControlProperty = 0 (arguments: UiCommandTargetProperty),
            /// Write one control property of the target.
            WriteControlProperty = 1 (arguments: UiCommandTargetValue),
            /// Return one clearable control property of the target to having no value of its own.
            ClearControlProperty = 2 (arguments: UiCommandTargetProperty),
            /// Read one custom presentation state.
            TryGetState = 3 (arguments: UiCommandTargetState),
            /// Write one custom presentation state.
            TrySetState = 4 (arguments: UiCommandTargetStateFlag),
            /// Add or remove one class.
            TrySetClass = 5 (arguments: UiCommandTargetClass),
            /// Focus the target.
            TryFocus = 6 (arguments: UiCommandTarget),
            /// Clear focus in one window.
            ClearFocus = 7 (arguments: UiCommandWindow),
            /// Move focus in one window.
            MoveFocus = 8 (arguments: UiCommandWindowDirection),
            /// Scroll the target into view.
            TryScrollIntoView = 9 (arguments: UiCommandTargetScroll),
            /// Open one popup.
            TryOpenPopup = 10 (arguments: UiCommandPopupAnchor),
            /// Close one popup.
            TryClosePopup = 11 (arguments: UiCommandTarget),
            /// Write one binding slot.
            TrySetBinding = 12 (arguments: UiCommandBindingValue),
            /// Read one binding slot.
            TryGetBinding = 13 (arguments: UiCommandBinding),
            /// Write many binding slots atomically.
            ApplyBindings = 14 (arguments: UiCommandBindingUpdates),
            /// Replace a collection's contents.
            ReplaceCollection = 15 (arguments: UiCommandCollectionRecords),
            /// Apply an ordered collection diff.
            ApplyCollectionDiff = 16 (arguments: UiCommandCollectionChanges),
            /// Hit test one window point.
            HitTestWindow = 17 (arguments: UiCommandHitTest),
            TryGetDocumentInstance = 18 (arguments: UiCommandCanvas),
            TryFindElement = 19 (arguments: UiCommandFindElement),
            TryFindCollectionItem = 20 (arguments: UiCommandFindItem),
            TryGetCollectionCount = 21 (arguments: UiCommandCollection),
            ResolveState = 22 (arguments: UiCommandStateName),
            /// Read whether one tree record is expanded.
            TryGetTreeExpanded = 23 (arguments: UiCommandTreeKey),
            /// Expand or collapse one tree record.
            TrySetTreeExpanded = 24 (arguments: UiCommandTreeKeyFlag),
            /// Materialize and focus a keyed record local element.
            TryFocusCollectionItem = 25 (arguments: UiCommandCollectionFocus),
            /// Replace everything one `<canvas>` element draws.
            ReplaceDrawList = 26 (arguments: UiCommandDrawList),
            /// Put text in place of a text field's selection, as typing does.
            TryReplaceSelection = 27 (arguments: UiCommandTargetText),
            /// Find every element of one document that matches a selector list.
            FindAll = 28 (arguments: UiCommandFindAll),
            /// Open one modal popup, with an optional explicit anchor.
            TryOpenModal = 32 (arguments: UiCommandPopupAnchor),
            /// Cancel what a published cancelable action would go on to do.
            PreventDefault = 33 (arguments: UiCommandSequence),
            AddEventListener = 34 (arguments: UiCommandListener),
            RemoveEventListener = 35 (arguments: UiCommandListenerId),
        }
    }
}

impl UiPresentationCommand {
    /// Identity of this command, read without decoding its arguments.
    ///
    /// Every command payload record starts with its `UiCommandId`, which the
    /// assertions below hold to.
    pub fn command(&self) -> Result<UiCommandId, crate::abi::AbiError> {
        UiCommandId::abi_read(self.payload_bytes())
    }
}

/// Every command payload record starts with its command identity.
const _: () = {
    const fn starts_with_command(fields: &[crate::abi::AbiFieldDesc]) -> bool {
        !fields.is_empty() && fields[0].offset == 0
    }

    assert!(starts_with_command(UiCommandTarget::ABI_FIELDS));
    assert!(starts_with_command(UiCommandCollectionFocus::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTreeKey::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTreeKeyFlag::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetState::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetStateFlag::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetClass::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetValue::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetProperty::ABI_FIELDS));
    assert!(starts_with_command(UiCommandWindow::ABI_FIELDS));
    assert!(starts_with_command(UiCommandWindowDirection::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetScroll::ABI_FIELDS));
    assert!(starts_with_command(UiCommandPopupAnchor::ABI_FIELDS));
    assert!(starts_with_command(UiCommandBindingValue::ABI_FIELDS));
    assert!(starts_with_command(UiCommandBinding::ABI_FIELDS));
    assert!(starts_with_command(UiCommandBindingUpdates::ABI_FIELDS));
    assert!(starts_with_command(UiCommandCollectionRecords::ABI_FIELDS));
    assert!(starts_with_command(UiCommandCollectionChanges::ABI_FIELDS));
    assert!(starts_with_command(UiCommandHitTest::ABI_FIELDS));
    assert!(starts_with_command(UiCommandDrawList::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetText::ABI_FIELDS));
    assert!(starts_with_command(UiCommandFindAll::ABI_FIELDS));
    assert!(starts_with_command(UiCommandSequence::ABI_FIELDS));
    assert!(starts_with_command(UiCommandListener::ABI_FIELDS));
    assert!(starts_with_command(UiCommandListenerId::ABI_FIELDS));
    assert!(core::mem::size_of::<UiPresentationCommand>() == 152);
};
