//! The closed presentation command union, generated from the canonical method
//! manifest.
//!
//! Every command carries its own [`UiCommandId`] as its first payload field,
//! so a result can be correlated without decoding the arguments. `ReadActions`
//! is the sole stream read and deliberately has no command variant.

use super::tree::{UiCommandTreeKey, UiCommandTreeKeyFlag};
use super::{
    UiCommandCanvas, UiCommandCollection, UiCommandCollectionFocus, UiCommandFindElement,
    UiCommandFindItem, UiCommandStateName,
};
use crate::abi::{AbiPayload8, AbiRecord, AbiType, UiBool};
use crate::arena::{UiSliceRef, UiStringRef};
use crate::binding::{UiBindingUpdate, UiCollectionChange, UiCollectionRecord};
use crate::ids::{UiBindingId, UiCollectionId, UiCommandId, UiElementId, UiPropertyId, UiStateId};
use crate::navigation::{UiFocusDirection, UiScrollAlignment};
use crate::option::{UiOptionCollectionKey, UiOptionElementId, UiOptionI64};
use crate::style::UiPropertyValue;
use crate::value::{UiCollectionKey, UiValue};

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
    /// A command writing text to its target.
    pub struct UiCommandTargetText {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Text in the owning message arena.
        pub text: UiStringRef,
    }
}

crate::abi_record! {
    /// A command writing a number to its target.
    pub struct UiCommandTargetNumber {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Value to write.
        pub number: f64,
    }
}

crate::abi_record! {
    /// A command writing a boolean to its target.
    pub struct UiCommandTargetFlag {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// One to enable, zero to disable.
        pub enabled: UiBool,
    }
}

crate::abi_record! {
    /// A command writing a selected index to its target.
    pub struct UiCommandTargetIndex {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Index to select; absent clears the selection.
        pub index: UiOptionI64,
    }
}

crate::abi_record! {
    /// A command writing a selected collection key to its target.
    pub struct UiCommandTargetKey {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Key to select; absent clears the selection.
        pub key: UiOptionCollectionKey,
    }
}

crate::abi_record! {
    /// A command writing a selected collection key list to its target.
    pub struct UiCommandTargetKeys {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Keys in the owning message arena.
        pub keys: UiSliceRef<UiCollectionKey>,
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
    /// A command naming one property of its target.
    pub struct UiCommandTargetProperty {
        /// Identity of this command.
        pub command: UiCommandId,
        /// Element the command addresses.
        pub element: UiElementId,
        /// Property the command addresses.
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
    /// A scroll container's requested offset in logical pixels.
    pub struct UiCommandScrollOffset {
        pub command: UiCommandId,
        pub element: UiElementId,
        pub x: f32,
        pub y: f32,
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

crate::abi_union! {
    /// One queued presentation command.
    pub struct UiPresentationCommand {
        /// Which presentation method this command is.
        kind: UiPresentationCommandKind,
        /// Decoded command arguments.
        data: UiPresentationCommandData,
        payload: AbiPayload8<144>,
        variants {
            /// Read the target's text.
            TryGetText = 0 (arguments: UiCommandTarget),
            /// Write the target's text.
            TrySetText = 1 (arguments: UiCommandTargetText),
            /// Read the target's number.
            TryGetNumber = 2 (arguments: UiCommandTarget),
            /// Write the target's number.
            TrySetNumber = 3 (arguments: UiCommandTargetNumber),
            /// Read whether the target is checked.
            TryGetChecked = 4 (arguments: UiCommandTarget),
            /// Set whether the target is checked.
            TrySetChecked = 5 (arguments: UiCommandTargetFlag),
            /// Read the target's selected index.
            TryGetSelectedIndex = 6 (arguments: UiCommandTarget),
            /// Write the target's selected index.
            TrySetSelectedIndex = 7 (arguments: UiCommandTargetIndex),
            /// Read the target's selected key.
            TryGetSelectedKey = 8 (arguments: UiCommandTarget),
            /// Write the target's selected key.
            TrySetSelectedKey = 9 (arguments: UiCommandTargetKey),
            /// Read the target's selected keys.
            TryGetSelectedKeys = 10 (arguments: UiCommandTarget),
            /// Write the target's selected keys.
            TrySetSelectedKeys = 11 (arguments: UiCommandTargetKeys),
            /// Read whether the target is enabled.
            TryGetEnabled = 12 (arguments: UiCommandTarget),
            /// Set whether the target is enabled.
            TrySetEnabled = 13 (arguments: UiCommandTargetFlag),
            /// Read whether the target is visible.
            TryGetVisible = 14 (arguments: UiCommandTarget),
            /// Set whether the target is visible.
            TrySetVisible = 15 (arguments: UiCommandTargetFlag),
            /// Read one custom presentation state.
            TryGetState = 16 (arguments: UiCommandTargetState),
            /// Write one custom presentation state.
            TrySetState = 17 (arguments: UiCommandTargetStateFlag),
            /// Add or remove one class.
            TrySetClass = 18 (arguments: UiCommandTargetClass),
            /// Write one style longhand.
            TrySetStyle = 19 (arguments: UiCommandTargetValue),
            /// Clear one style longhand.
            TryClearStyle = 20 (arguments: UiCommandTargetProperty),
            /// Focus the target.
            TryFocus = 21 (arguments: UiCommandTarget),
            /// Clear focus in one window.
            ClearFocus = 22 (arguments: UiCommandWindow),
            /// Move focus in one window.
            MoveFocus = 23 (arguments: UiCommandWindowDirection),
            /// Read the target's box.
            TryGetElementRect = 24 (arguments: UiCommandTarget),
            /// Scroll the target into view.
            TryScrollIntoView = 25 (arguments: UiCommandTargetScroll),
            /// Open one popup.
            TryOpenPopup = 26 (arguments: UiCommandPopupAnchor),
            /// Close one popup.
            TryClosePopup = 27 (arguments: UiCommandTarget),
            /// Write one binding slot.
            TrySetBinding = 28 (arguments: UiCommandBindingValue),
            /// Read one binding slot.
            TryGetBinding = 29 (arguments: UiCommandBinding),
            /// Write many binding slots atomically.
            ApplyBindings = 30 (arguments: UiCommandBindingUpdates),
            /// Replace a collection's contents.
            ReplaceCollection = 31 (arguments: UiCommandCollectionRecords),
            /// Apply an ordered collection diff.
            ApplyCollectionDiff = 32 (arguments: UiCommandCollectionChanges),
            /// Hit test one window point.
            HitTestWindow = 33 (arguments: UiCommandHitTest),
            TryGetDocumentInstance = 34 (arguments: UiCommandCanvas),
            TryFindElement = 35 (arguments: UiCommandFindElement),
            TryFindCollectionItem = 36 (arguments: UiCommandFindItem),
            TryGetCollectionCount = 37 (arguments: UiCommandCollection),
            ResolveState = 38 (arguments: UiCommandStateName),
            /// Read whether one tree record is expanded.
            TryGetTreeExpanded = 39 (arguments: UiCommandTreeKey),
            /// Expand or collapse one tree record.
            TrySetTreeExpanded = 40 (arguments: UiCommandTreeKeyFlag),
            /// Materialize and focus a keyed record local element.
            TryFocusCollectionItem = 41 (arguments: UiCommandCollectionFocus),
            TrySetScrollOffset = 42 (arguments: UiCommandScrollOffset),
            /// Read whether the target contains keyboard focus.
            TryGetFocusWithin = 43 (arguments: UiCommandTarget),
            /// Read one property of the target.
            TryGet = 44 (arguments: UiCommandTargetProperty),
            /// Write one property of the target.
            TrySet = 45 (arguments: UiCommandTargetValue),
            /// Return one property of the target to having no value of its own.
            TryClear = 46 (arguments: UiCommandTargetProperty),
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
    assert!(starts_with_command(UiCommandTargetText::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetNumber::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetFlag::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetIndex::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetKey::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetKeys::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetState::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetStateFlag::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetClass::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetValue::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetProperty::ABI_FIELDS));
    assert!(starts_with_command(UiCommandWindow::ABI_FIELDS));
    assert!(starts_with_command(UiCommandWindowDirection::ABI_FIELDS));
    assert!(starts_with_command(UiCommandTargetScroll::ABI_FIELDS));
    assert!(starts_with_command(UiCommandScrollOffset::ABI_FIELDS));
    assert!(starts_with_command(UiCommandPopupAnchor::ABI_FIELDS));
    assert!(starts_with_command(UiCommandBindingValue::ABI_FIELDS));
    assert!(starts_with_command(UiCommandBinding::ABI_FIELDS));
    assert!(starts_with_command(UiCommandBindingUpdates::ABI_FIELDS));
    assert!(starts_with_command(UiCommandCollectionRecords::ABI_FIELDS));
    assert!(starts_with_command(UiCommandCollectionChanges::ABI_FIELDS));
    assert!(starts_with_command(UiCommandHitTest::ABI_FIELDS));
    assert!(core::mem::size_of::<UiPresentationCommand>() == 152);
};
