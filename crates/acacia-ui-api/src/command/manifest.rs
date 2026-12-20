//! The closed presentation command union, generated from the canonical method
//! manifest.
//!
//! Every command carries its own [`UICommandId`] as its first payload field,
//! so a result can be correlated without decoding the arguments. `ReadActions`
//! is the sole stream read and deliberately has no command variant.

use super::tree::{UICommandTreeKey, UICommandTreeKeyFlag};
use super::{
    UICommandCanvas, UICommandCollection, UICommandCollectionFocus, UICommandDrawList, UICommandFindAll,
    UICommandFindElement, UICommandFindItem, UICommandStateName, UICommandTargetText,
};
use crate::abi::{AbiPayload8, AbiRecord, AbiType, UIBool};
use crate::arena::{UISliceRef, UIStringRef};
use crate::binding::{UIBindingUpdate, UICollectionChange, UICollectionRecord};
use crate::ids::{UIBindingId, UICollectionId, UICommandId, UIElementId, UIPropertyId, UIStateId};
use crate::navigation::{UIFocusDirection, UIScrollAlignment};
use crate::option::UIOptionElementId;
use crate::style::UIPropertyValue;
use crate::value::UIValue;
use crate::{UIListenerId, UIListenerOptions};

crate::abi_record! {
    /// A command naming only its target element.
    pub struct UICommandTarget {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
    }
}

crate::abi_record! {
    /// A command reading one custom presentation state.
    pub struct UICommandTargetState {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
        /// Custom state to read.
        pub state: UIStateId,
    }
}

crate::abi_record! {
    /// A command writing one custom presentation state.
    pub struct UICommandTargetStateFlag {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
        /// Custom state to write.
        pub state: UIStateId,
        /// One to set the state, zero to clear it.
        pub enabled: UIBool,
    }
}

crate::abi_record! {
    /// A command toggling one class on its target.
    pub struct UICommandTargetClass {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
        /// Class name in the owning message arena.
        pub class: UIStringRef,
        /// One to add the class, zero to remove it.
        pub enabled: UIBool,
    }
}

crate::abi_record! {
    /// A command writing one property of its target.
    pub struct UICommandTargetValue {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
        /// Property to write.
        pub property: UIPropertyId,
        /// Typed value to write.
        pub value: UIPropertyValue,
    }
}

crate::abi_record! {
    /// A command naming one control property of its target.
    pub struct UICommandTargetProperty {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
        /// Control property the command addresses.
        pub property: UIPropertyId,
    }
}

crate::abi_record! {
    /// A command naming only its target window.
    pub struct UICommandWindow {
        /// Identity of this command.
        pub command: UICommandId,
        /// Window the command addresses.
        pub window: u64,
    }
}

crate::abi_record! {
    /// A command moving focus within one window.
    pub struct UICommandWindowDirection {
        /// Identity of this command.
        pub command: UICommandId,
        /// Window the command addresses.
        pub window: u64,
        /// Direction focus travels in.
        pub direction: UIFocusDirection,
    }
}

crate::abi_record! {
    /// A command scrolling its target into view.
    pub struct UICommandTargetScroll {
        /// Identity of this command.
        pub command: UICommandId,
        /// Element the command addresses.
        pub element: UIElementId,
        /// Alignment along the block axis.
        pub block: UIScrollAlignment,
        /// Alignment along the inline axis.
        pub inline: UIScrollAlignment,
    }
}

crate::abi_record! {
    /// A command opening one popup against an anchor.
    pub struct UICommandPopupAnchor {
        /// Identity of this command.
        pub command: UICommandId,
        /// Popup to open.
        pub popup: UIElementId,
        /// Anchor to open against; absent uses the popup's authored anchor.
        pub anchor: UIOptionElementId,
    }
}

crate::abi_record! {
    /// A command writing one binding slot.
    pub struct UICommandBindingValue {
        /// Identity of this command.
        pub command: UICommandId,
        pub document_instance: crate::UIDocumentInstanceId,
        /// Binding slot to write.
        pub binding: UIBindingId,
        /// Value to write.
        pub value: UIValue,
    }
}

crate::abi_record! {
    /// A command naming one binding slot.
    pub struct UICommandBinding {
        /// Identity of this command.
        pub command: UICommandId,
        pub document_instance: crate::UIDocumentInstanceId,
        /// Binding slot the command addresses.
        pub binding: UIBindingId,
    }
}

crate::abi_record! {
    /// A command writing many binding slots atomically.
    pub struct UICommandBindingUpdates {
        /// Identity of this command.
        pub command: UICommandId,
        pub document_instance: crate::UIDocumentInstanceId,
        /// Updates in the owning message arena.
        pub updates: UISliceRef<UIBindingUpdate>,
    }
}

crate::abi_record! {
    /// A command replacing a collection's whole contents.
    pub struct UICommandCollectionRecords {
        /// Identity of this command.
        pub command: UICommandId,
        /// Mounted document instance receiving the replacement.
        pub document_instance: crate::UIDocumentInstanceId,
        /// Collection the command addresses.
        pub collection: UICollectionId,
        /// Replacement records in the owning message arena.
        pub records: UISliceRef<UICollectionRecord>,
    }
}

crate::abi_record! {
    /// A command applying an ordered diff to a collection.
    pub struct UICommandCollectionChanges {
        /// Identity of this command.
        pub command: UICommandId,
        /// Mounted document instance receiving the diff.
        pub document_instance: crate::UIDocumentInstanceId,
        /// Collection the command addresses.
        pub collection: UICollectionId,
        /// Changes in the owning message arena.
        pub changes: UISliceRef<UICollectionChange>,
    }
}

crate::abi_record! {
    /// A command hit testing one window point.
    pub struct UICommandHitTest {
        /// Identity of this command.
        pub command: UICommandId,
        /// Window the command addresses.
        pub window: u64,
        /// Point to test, horizontal, in logical window coordinates.
        pub window_x: f32,
        /// Point to test, vertical, in logical window coordinates.
        pub window_y: f32,
    }
}

crate::abi_record! {
    /// Register one listener for an event on an element.
    pub struct UICommandListener {
        pub command: UICommandId,
        pub element: UIElementId,
        /// The callable the registering side resolves into the slot's
        /// callback: a GC handle for managed code. The slot owns it once the
        /// command is served.
        pub callback: u64,
        /// Lowercase DOM event name (for example `"click"`, `"keydown"`).
        pub event_type: UIStringRef,
        pub options: UIListenerOptions,
    }
}

crate::abi_record! {
    /// Remove a listener from an element.
    pub struct UICommandListenerId {
        pub command: UICommandId,
        pub element: UIElementId,
        pub listener: UIListenerId,
    }
}

crate::abi_union! {
    /// One queued presentation command.
    pub struct UIPresentationCommand {
        /// Which presentation method this command is.
        kind: UIPresentationCommandKind,
        /// Decoded command arguments.
        data: UIPresentationCommandData,
        payload: AbiPayload8<144>,
        variants {
            /// Read one control property of the target.
            ReadControlProperty = 0 (arguments: UICommandTargetProperty),
            /// Write one control property of the target.
            WriteControlProperty = 1 (arguments: UICommandTargetValue),
            /// Return one clearable control property of the target to having no value of its own.
            ClearControlProperty = 2 (arguments: UICommandTargetProperty),
            /// Read one custom presentation state.
            TryGetState = 3 (arguments: UICommandTargetState),
            /// Write one custom presentation state.
            TrySetState = 4 (arguments: UICommandTargetStateFlag),
            /// Add or remove one class.
            TrySetClass = 5 (arguments: UICommandTargetClass),
            /// Focus the target.
            TryFocus = 6 (arguments: UICommandTarget),
            /// Clear focus in one window.
            ClearFocus = 7 (arguments: UICommandWindow),
            /// Move focus in one window.
            MoveFocus = 8 (arguments: UICommandWindowDirection),
            /// Scroll the target into view.
            TryScrollIntoView = 9 (arguments: UICommandTargetScroll),
            /// Open one popup.
            TryOpenPopup = 10 (arguments: UICommandPopupAnchor),
            /// Close one popup.
            TryClosePopup = 11 (arguments: UICommandTarget),
            /// Write one binding slot.
            TrySetBinding = 12 (arguments: UICommandBindingValue),
            /// Read one binding slot.
            TryGetBinding = 13 (arguments: UICommandBinding),
            /// Write many binding slots atomically.
            ApplyBindings = 14 (arguments: UICommandBindingUpdates),
            /// Replace a collection's contents.
            ReplaceCollection = 15 (arguments: UICommandCollectionRecords),
            /// Apply an ordered collection diff.
            ApplyCollectionDiff = 16 (arguments: UICommandCollectionChanges),
            /// Hit test one window point.
            HitTestWindow = 17 (arguments: UICommandHitTest),
            TryGetDocumentInstance = 18 (arguments: UICommandCanvas),
            TryFindElement = 19 (arguments: UICommandFindElement),
            TryFindCollectionItem = 20 (arguments: UICommandFindItem),
            TryGetCollectionCount = 21 (arguments: UICommandCollection),
            ResolveState = 22 (arguments: UICommandStateName),
            /// Read whether one tree record is expanded.
            TryGetTreeExpanded = 23 (arguments: UICommandTreeKey),
            /// Expand or collapse one tree record.
            TrySetTreeExpanded = 24 (arguments: UICommandTreeKeyFlag),
            /// Materialize and focus a keyed record local element.
            TryFocusCollectionItem = 25 (arguments: UICommandCollectionFocus),
            /// Replace everything one `<canvas>` element draws.
            ReplaceDrawList = 26 (arguments: UICommandDrawList),
            /// Put text in place of a text field's selection, as typing does.
            TryReplaceSelection = 27 (arguments: UICommandTargetText),
            /// Find every element of one document that matches a selector list.
            FindAll = 28 (arguments: UICommandFindAll),
            /// Open one modal popup, with an optional explicit anchor.
            TryOpenModal = 32 (arguments: UICommandPopupAnchor),
            AddEventListener = 34 (arguments: UICommandListener),
            RemoveEventListener = 35 (arguments: UICommandListenerId),
        }
    }
}

impl UIPresentationCommand {
    /// Identity of this command, read without decoding its arguments.
    ///
    /// Every command payload record starts with its `UICommandId`, which the
    /// assertions below hold to.
    pub fn command(&self) -> Result<UICommandId, crate::abi::AbiDecodeError> {
        UICommandId::abi_read(self.payload_bytes())
    }
}

/// Every command payload record starts with its command identity.
const _: () = {
    const fn starts_with_command(fields: &[crate::abi::AbiFieldDesc]) -> bool {
        !fields.is_empty() && fields[0].offset == 0
    }

    assert!(starts_with_command(UICommandTarget::ABI_FIELDS));
    assert!(starts_with_command(UICommandCollectionFocus::ABI_FIELDS));
    assert!(starts_with_command(UICommandTreeKey::ABI_FIELDS));
    assert!(starts_with_command(UICommandTreeKeyFlag::ABI_FIELDS));
    assert!(starts_with_command(UICommandTargetState::ABI_FIELDS));
    assert!(starts_with_command(UICommandTargetStateFlag::ABI_FIELDS));
    assert!(starts_with_command(UICommandTargetClass::ABI_FIELDS));
    assert!(starts_with_command(UICommandTargetValue::ABI_FIELDS));
    assert!(starts_with_command(UICommandTargetProperty::ABI_FIELDS));
    assert!(starts_with_command(UICommandWindow::ABI_FIELDS));
    assert!(starts_with_command(UICommandWindowDirection::ABI_FIELDS));
    assert!(starts_with_command(UICommandTargetScroll::ABI_FIELDS));
    assert!(starts_with_command(UICommandPopupAnchor::ABI_FIELDS));
    assert!(starts_with_command(UICommandBindingValue::ABI_FIELDS));
    assert!(starts_with_command(UICommandBinding::ABI_FIELDS));
    assert!(starts_with_command(UICommandBindingUpdates::ABI_FIELDS));
    assert!(starts_with_command(UICommandCollectionRecords::ABI_FIELDS));
    assert!(starts_with_command(UICommandCollectionChanges::ABI_FIELDS));
    assert!(starts_with_command(UICommandHitTest::ABI_FIELDS));
    assert!(starts_with_command(UICommandDrawList::ABI_FIELDS));
    assert!(starts_with_command(UICommandTargetText::ABI_FIELDS));
    assert!(starts_with_command(UICommandFindAll::ABI_FIELDS));
    assert!(starts_with_command(UICommandListener::ABI_FIELDS));
    assert!(starts_with_command(UICommandListenerId::ABI_FIELDS));
    assert!(core::mem::size_of::<UIPresentationCommand>() == 152);
};
