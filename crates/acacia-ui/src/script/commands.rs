//! The queue a script writes presentation commands into.

use core::time::Duration;

use acacia_ecs::Resource;
use acacia_ui_api::{
    UiBindingId, UiBindingUpdate, UiBool, UiCollectionChange, UiCollectionFieldValue,
    UiCollectionId, UiCollectionKey, UiCollectionRecord, UiCommandBinding, UiCommandBindingUpdates,
    UiCommandBindingValue, UiCommandCollectionChanges, UiCommandCollectionRecords,
    UiCommandHitTest, UiCommandId, UiCommandPopupAnchor, UiCommandTarget, UiCommandTargetClass,
    UiCommandTargetFlag, UiCommandTargetIndex, UiCommandTargetKey, UiCommandTargetKeys,
    UiCommandTargetNumber, UiCommandTargetProperty, UiCommandTargetScroll, UiCommandTargetState,
    UiCommandTargetStateFlag, UiCommandTargetText, UiCommandTargetValue, UiCommandWindow,
    UiCommandWindowDirection, UiDocumentInstanceId, UiElementId, UiFocusDirection,
    UiOptionCollectionKey, UiOptionI64, UiPresentationCommand, UiPresentationCommandData,
    UiPropertyId, UiPropertyValue, UiScrollAlignment, UiStateId, UiValue,
};

use super::arena::UiMessageArena;
mod collection_focus;
mod property;
mod scroll;
mod tree;

/// Presentation commands a frame has queued but not yet applied.
///
/// The queue is the script-writable half of the presentation surface: a script
/// names an element and a facet of it, the command lands here with an identity
/// of its own, and the apply pass answers every one of them with a
/// [`UiCommandResult`](acacia_ui_api::UiCommandResult) in the snapshot the next
/// frame publishes. Nothing here touches the document, and nothing here is
/// applied where it is written -- writing a command is always a request.
///
/// Commands are the canonical [`UiPresentationCommand`] records, so the queue a
/// script fills and the queue a managed caller fills are the same queue read
/// the same way. The builders below exist so a caller never spells an arena
/// offset itself.
#[derive(Default, Debug)]
pub struct UiPresentationCommands {
    pub(super) arena: UiMessageArena,
    commands: Vec<UiPresentationCommand>,
    next: u64,
    declared: Vec<UiElementId>,
    frame_after: Option<Duration>,
}

/// The order declared elements are held and published in.
///
/// A `UiElementId` is an opaque record with no ordering of its own, so the
/// declaration list is kept in slot order explicitly. That is what makes the
/// published snapshot's element order a function of the declarations rather
/// than of the order they happened to be made in.
fn declaration_key(element: UiElementId) -> (u64, u32) {
    (element.slot, element.generation)
}

impl Resource for UiPresentationCommands {}

impl UiPresentationCommands {
    /// An empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// The commands queued so far, in the order they were written.
    pub fn commands(&self) -> &[UiPresentationCommand] {
        &self.commands
    }

    /// The arena every reference inside a queued command names.
    pub fn arena(&self) -> &[u8] {
        self.arena.bytes()
    }

    /// Spell `text` as a collection key.
    ///
    /// A text key names bytes rather than carrying them, so it is built here
    /// rather than by the caller: the reference it holds names this queue's own
    /// arena and stays valid exactly as long as the commands that carry it.
    pub fn text_key(&mut self, text: &str) -> UiCollectionKey {
        UiCollectionKey::text(self.arena.push_str(text))
    }

    /// Spell `text` as a runtime value, interned the same way as a text key.
    pub fn text_value(&mut self, text: &str) -> UiValue {
        UiValue::text(self.arena.push_str(text))
    }

    /// Declare that the published snapshot should carry `element`.
    ///
    /// The snapshot's schema is closed and its element records are the declared
    /// ones, so a consumer says which elements it is reading before it reads
    /// them rather than receiving a copy of the whole document every frame. A
    /// declaration is a standing one: it holds until it is released, and
    /// declaring the same element twice declares it once.
    ///
    /// Returns whether the declaration was new.
    pub fn declare_access(&mut self, element: UiElementId) -> bool {
        match self
            .declared
            .binary_search_by_key(&declaration_key(element), |held| declaration_key(*held))
        {
            Ok(_) => false,
            Err(at) => {
                self.declared.insert(at, element);
                true
            }
        }
    }

    /// Stop carrying `element` in the published snapshot.
    ///
    /// Returns whether it had been declared.
    pub fn release_access(&mut self, element: UiElementId) -> bool {
        match self
            .declared
            .binary_search_by_key(&declaration_key(element), |held| declaration_key(*held))
        {
            Ok(at) => {
                self.declared.remove(at);
                true
            }
            Err(_) => false,
        }
    }

    /// The elements the published snapshot carries records for.
    pub fn declared_access(&self) -> &[UiElementId] {
        &self.declared
    }

    /// Whether `element` is declared.
    pub fn declares(&self, element: UiElementId) -> bool {
        self.declared
            .binary_search_by_key(&declaration_key(element), |held| declaration_key(*held))
            .is_ok()
    }

    /// Whether nothing is queued.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Take the queue's contents, leaving it empty and ready for the next
    /// frame. The identity counter is deliberately not reset: a command id is
    /// unique for the life of the queue, so a result can never be matched to
    /// the wrong request.
    pub fn take(&mut self) -> (Vec<UiPresentationCommand>, UiMessageArena) {
        (
            core::mem::take(&mut self.commands),
            core::mem::take(&mut self.arena),
        )
    }

    /// Ask for a frame once `delay` has passed, for presentation that changes
    /// with time alone, such as a message that dismisses itself. A host that
    /// draws only on change would otherwise sleep through it. The earliest
    /// request wins, and the host is asked when the queue is applied.
    pub fn request_frame_after(&mut self, delay: Duration) {
        self.frame_after = Some(self.frame_after.map_or(delay, |held| held.min(delay)));
    }

    /// Take the frame request the queue holds, leaving none.
    pub fn take_frame_request(&mut self) -> Option<Duration> {
        self.frame_after.take()
    }

    /// The next unused command identity.
    pub(super) fn claim(&mut self) -> UiCommandId {
        self.next += 1;
        UiCommandId::new(self.next)
    }

    /// Queue `data` and answer the identity its result will carry.
    pub(super) fn push(
        &mut self,
        command: UiCommandId,
        data: UiPresentationCommandData,
    ) -> UiCommandId {
        self.commands.push(UiPresentationCommand::new(data));
        command
    }

    /// Queue a command that names only its target.
    fn target(
        &mut self,
        element: UiElementId,
        wrap: fn(UiCommandTarget) -> UiPresentationCommandData,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(command, wrap(UiCommandTarget { command, element }))
    }

    /// Read an element's text.
    pub fn get_text(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetText)
    }

    /// Write an element's text.
    pub fn set_text(&mut self, element: UiElementId, text: &str) -> UiCommandId {
        let command = self.claim();
        let text = self.arena.push_str(text);
        self.push(
            command,
            UiPresentationCommandData::TrySetText(UiCommandTargetText {
                command,
                element,
                text,
            }),
        )
    }

    /// Read an element's number.
    pub fn get_number(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetNumber)
    }

    /// Write an element's number.
    pub fn set_number(&mut self, element: UiElementId, number: f64) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TrySetNumber(UiCommandTargetNumber {
                command,
                element,
                number,
            }),
        )
    }

    /// Read whether an element is checked.
    pub fn get_checked(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetChecked)
    }

    /// Write whether an element is checked.
    pub fn set_checked(&mut self, element: UiElementId, checked: bool) -> UiCommandId {
        self.flag(element, checked, UiPresentationCommandData::TrySetChecked)
    }

    /// Read whether an element is enabled.
    pub fn get_enabled(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetEnabled)
    }

    /// Write whether an element is enabled.
    pub fn set_enabled(&mut self, element: UiElementId, enabled: bool) -> UiCommandId {
        self.flag(element, enabled, UiPresentationCommandData::TrySetEnabled)
    }

    /// Read whether an element is visible.
    pub fn get_visible(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetVisible)
    }

    /// Read whether an element or one of its descendants holds UI focus.
    pub fn get_focus_within(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetFocusWithin)
    }

    /// Write whether an element is visible.
    pub fn set_visible(&mut self, element: UiElementId, visible: bool) -> UiCommandId {
        self.flag(element, visible, UiPresentationCommandData::TrySetVisible)
    }

    fn flag(
        &mut self,
        element: UiElementId,
        enabled: bool,
        wrap: fn(UiCommandTargetFlag) -> UiPresentationCommandData,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            wrap(UiCommandTargetFlag {
                command,
                element,
                enabled: UiBool::from(enabled),
            }),
        )
    }

    /// Read an element's selected index.
    pub fn get_selected_index(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetSelectedIndex)
    }

    /// Write an element's selected index, or clear it with `None`.
    pub fn set_selected_index(&mut self, element: UiElementId, index: Option<i64>) -> UiCommandId {
        let command = self.claim();
        let index = UiOptionI64::from(index);
        self.push(
            command,
            UiPresentationCommandData::TrySetSelectedIndex(UiCommandTargetIndex {
                command,
                element,
                index,
            }),
        )
    }

    /// Read an element's selected key.
    pub fn get_selected_key(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetSelectedKey)
    }

    /// Write an element's selected key, or clear it with `None`.
    pub fn set_selected_key(
        &mut self,
        element: UiElementId,
        key: Option<UiCollectionKey>,
    ) -> UiCommandId {
        let command = self.claim();
        let key = UiOptionCollectionKey::from(key);
        self.push(
            command,
            UiPresentationCommandData::TrySetSelectedKey(UiCommandTargetKey {
                command,
                element,
                key,
            }),
        )
    }

    /// Read an element's selected keys.
    pub fn get_selected_keys(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetSelectedKeys)
    }

    /// Write an element's selected keys.
    pub fn set_selected_keys(
        &mut self,
        element: UiElementId,
        keys: &[UiCollectionKey],
    ) -> UiCommandId {
        let command = self.claim();
        let keys = self.arena.push_slice(keys);
        self.push(
            command,
            UiPresentationCommandData::TrySetSelectedKeys(UiCommandTargetKeys {
                command,
                element,
                keys,
            }),
        )
    }

    /// Read whether a custom presentation state is set on an element.
    pub fn get_state(&mut self, element: UiElementId, state: UiStateId) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryGetState(UiCommandTargetState {
                command,
                element,
                state,
            }),
        )
    }

    /// Set or clear a custom presentation state on an element.
    pub fn set_state(
        &mut self,
        element: UiElementId,
        state: UiStateId,
        enabled: bool,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TrySetState(UiCommandTargetStateFlag {
                command,
                element,
                state,
                enabled: UiBool::from(enabled),
            }),
        )
    }

    /// Add or remove one class on an element.
    pub fn set_class(&mut self, element: UiElementId, class: &str, enabled: bool) -> UiCommandId {
        let command = self.claim();
        let class = self.arena.push_str(class);
        self.push(
            command,
            UiPresentationCommandData::TrySetClass(UiCommandTargetClass {
                command,
                element,
                class,
                enabled: UiBool::from(enabled),
            }),
        )
    }

    /// Write one longhand override on an element.
    pub fn set_style(
        &mut self,
        element: UiElementId,
        property: UiPropertyId,
        value: UiPropertyValue,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TrySetStyle(UiCommandTargetValue {
                command,
                element,
                property,
                value,
            }),
        )
    }

    /// Drop one longhand override on an element.
    pub fn clear_style(&mut self, element: UiElementId, property: UiPropertyId) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryClearStyle(UiCommandTargetProperty {
                command,
                element,
                property,
            }),
        )
    }

    /// Open a popup, against `anchor` where one is named and against what the
    /// popup itself is written to open against otherwise.
    pub fn open_popup(&mut self, popup: UiElementId, anchor: Option<UiElementId>) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryOpenPopup(UiCommandPopupAnchor {
                command,
                popup,
                anchor: anchor.into(),
            }),
        )
    }

    /// Close a popup, and everything it opened.
    pub fn close_popup(&mut self, popup: UiElementId) -> UiCommandId {
        self.target(popup, UiPresentationCommandData::TryClosePopup)
    }

    /// Move focus to an element.
    pub fn focus(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryFocus)
    }

    /// Clear focus in a window.
    pub fn clear_focus(&mut self, window: u64) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::ClearFocus(UiCommandWindow { command, window }),
        )
    }

    /// Move focus in a window.
    pub fn move_focus(&mut self, window: u64, direction: UiFocusDirection) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::MoveFocus(UiCommandWindowDirection {
                command,
                window,
                direction,
            }),
        )
    }

    /// Read an element's box.
    pub fn get_element_rect(&mut self, element: UiElementId) -> UiCommandId {
        self.target(element, UiPresentationCommandData::TryGetElementRect)
    }

    /// Bring an element into view through the ordinary ancestor scroll state.
    pub fn scroll_into_view(
        &mut self,
        element: UiElementId,
        block: UiScrollAlignment,
        inline: UiScrollAlignment,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryScrollIntoView(UiCommandTargetScroll {
                command,
                element,
                block,
                inline,
            }),
        )
    }

    /// Read one binding slot.
    pub fn get_binding(
        &mut self,
        document_instance: UiDocumentInstanceId,
        binding: UiBindingId,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryGetBinding(UiCommandBinding {
                command,
                document_instance,
                binding,
            }),
        )
    }

    /// Write one binding slot.
    pub fn set_binding(
        &mut self,
        document_instance: UiDocumentInstanceId,
        binding: UiBindingId,
        value: UiValue,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TrySetBinding(UiCommandBindingValue {
                command,
                document_instance,
                binding,
                value,
            }),
        )
    }

    /// Spell a record whose fields live in this queue's arena.
    ///
    /// A record names its field values rather than carrying them, so it is
    /// built here for the same reason a text key is: the reference it holds
    /// names this queue's own arena.
    pub fn record(
        &mut self,
        key: UiCollectionKey,
        fields: &[UiCollectionFieldValue],
    ) -> UiCollectionRecord {
        UiCollectionRecord {
            key,
            parent: UiOptionCollectionKey::none(),
            fields: self.arena.push_slice(fields),
        }
    }

    /// Replace everything one collection holds.
    pub fn replace_collection(
        &mut self,
        document_instance: acacia_ui_api::UiDocumentInstanceId,
        collection: UiCollectionId,
        records: &[UiCollectionRecord],
    ) -> UiCommandId {
        let command = self.claim();
        let records = self.arena.push_slice(records);
        self.push(
            command,
            UiPresentationCommandData::ReplaceCollection(UiCommandCollectionRecords {
                command,
                document_instance,
                collection,
                records,
            }),
        )
    }

    /// Apply an ordered diff to one collection as one transaction.
    pub fn apply_collection_diff(
        &mut self,
        document_instance: acacia_ui_api::UiDocumentInstanceId,
        collection: UiCollectionId,
        changes: &[UiCollectionChange],
    ) -> UiCommandId {
        let command = self.claim();
        let changes = self.arena.push_slice(changes);
        self.push(
            command,
            UiPresentationCommandData::ApplyCollectionDiff(UiCommandCollectionChanges {
                command,
                document_instance,
                collection,
                changes,
            }),
        )
    }

    /// Apply several binding writes as one transaction.
    pub fn apply_bindings(
        &mut self,
        document_instance: UiDocumentInstanceId,
        updates: &[UiBindingUpdate],
    ) -> UiCommandId {
        let command = self.claim();
        let updates = self.arena.push_slice(updates);
        self.push(
            command,
            UiPresentationCommandData::ApplyBindings(UiCommandBindingUpdates {
                command,
                document_instance,
                updates,
            }),
        )
    }

    /// Hit test one window point.
    pub fn hit_test_window(&mut self, window: u64, window_x: f32, window_y: f32) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::HitTestWindow(UiCommandHitTest {
                command,
                window,
                window_x,
                window_y,
            }),
        )
    }
}

#[path = "commands/query.rs"]
mod query;
