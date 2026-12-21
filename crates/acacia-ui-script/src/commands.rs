//! The queue a script writes presentation commands into.

use core::time::Duration;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_events::entity_to_u64;
use acacia_ui_api::{
    UIBindingId, UIBindingUpdate, UIBool, UICollectionChange, UICollectionFieldValue, UICollectionId, UICollectionKey,
    UICollectionRecord, UICommandBinding, UICommandBindingUpdates, UICommandBindingValue, UICommandCollectionChanges,
    UICommandCollectionRecords, UICommandHitTest, UICommandId, UICommandPopupAnchor, UICommandTarget,
    UICommandTargetClass, UICommandTargetScroll, UICommandTargetState, UICommandTargetStateFlag, UICommandWindow,
    UICommandWindowDirection, UIDocumentInstanceId, UIFocusDirection, UIOptionCollectionKey, UIPresentationCommand,
    UIPresentationCommandData, UIPropertyId, UIPropertyValue, UIPropertyValueData as Data, UIScrollAlignment,
    UIStateId, UIValue,
};

use super::arena::UIMessageArena;
mod collection_focus;
mod draw;
mod listeners;
mod property;
mod scroll;
mod text_selection;
mod tree;

/// Presentation commands a frame has queued but not yet applied.
///
/// The queue is the script-writable half of the presentation surface: a script
/// names an element and a facet of it, the command lands here with an identity
/// of its own, and the apply pass answers every one of them with a
/// [`UICommandResult`](acacia_ui_api::UICommandResult) in the snapshot the next
/// frame publishes. Nothing here touches the document, and nothing here is
/// applied where it is written -- writing a command is always a request.
///
/// Commands are the canonical [`UIPresentationCommand`] records, so the queue a
/// script fills and the queue a managed caller fills are the same queue read
/// the same way. The builders below exist so a caller never spells an arena
/// offset itself.
#[derive(Default, Debug)]
pub struct UIPresentationCommands {
    pub(super) arena: UIMessageArena,
    commands: Vec<UIPresentationCommand>,
    next: u64,
    declared: Vec<Entity>,
    frame_after: Option<Duration>,
}

/// The order declared elements are held and published in.
///
/// The declaration list is kept in wire-key order explicitly. That is what
/// makes the published snapshot's element order a function of the declarations
/// rather than of the order they happened to be made in.
fn declaration_key(element: Entity) -> u64 {
    entity_to_u64(element)
}

impl Resource for UIPresentationCommands {}

impl UIPresentationCommands {
    /// An empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// The commands queued so far, in the order they were written.
    pub fn commands(&self) -> &[UIPresentationCommand] {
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
    pub fn text_key(&mut self, text: &str) -> UICollectionKey {
        UICollectionKey::text(self.arena.push_str(text))
    }

    /// Spell `text` as a runtime value, interned the same way as a text key.
    pub fn text_value(&mut self, text: &str) -> UIValue {
        UIValue::text(self.arena.push_str(text))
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
    pub fn declare_access(&mut self, element: Entity) -> bool {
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
    pub fn release_access(&mut self, element: Entity) -> bool {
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
    pub fn declared_access(&self) -> &[Entity] {
        &self.declared
    }

    /// Whether `element` is declared.
    pub fn declares(&self, element: Entity) -> bool {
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
    pub fn take(&mut self) -> (Vec<UIPresentationCommand>, UIMessageArena) {
        (core::mem::take(&mut self.commands), core::mem::take(&mut self.arena))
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
    pub(super) fn claim(&mut self) -> UICommandId {
        self.next += 1;
        UICommandId::new(self.next)
    }

    /// Queue `data` and answer the identity its result will carry.
    pub(super) fn push(&mut self, command: UICommandId, data: UIPresentationCommandData) -> UICommandId {
        self.commands.push(UIPresentationCommand::new(data));
        command
    }

    /// Queue a command that names only its target.
    fn target(&mut self, element: Entity, wrap: fn(UICommandTarget) -> UIPresentationCommandData) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            wrap(UICommandTarget {
                command,
                element: entity_to_u64(element),
            }),
        )
    }

    /// Read an element's text.
    pub fn get_text(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::TEXT)
    }

    /// Write an element's text.
    pub fn set_text(&mut self, element: Entity, text: &str) -> UICommandId {
        let text = UIPropertyValue::new(Data::String(self.arena.push_str(text)));
        self.set_control(element, UIPropertyId::TEXT, text)
    }

    /// Read an element's number.
    pub fn get_number(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::VALUE)
    }

    /// Write an element's number.
    pub fn set_number(&mut self, element: Entity, number: f64) -> UICommandId {
        self.set_control(element, UIPropertyId::VALUE, UIPropertyValue::new(Data::Number(number)))
    }

    /// Read an input's value as a number, answered with no value while it
    /// holds none.
    pub fn get_value_as_number(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::VALUE_AS_NUMBER)
    }

    /// Write an input's value as a number, or empty it with `None`.
    pub fn set_value_as_number(&mut self, element: Entity, number: Option<f64>) -> UICommandId {
        match number {
            Some(number) => self.set_control(
                element,
                UIPropertyId::VALUE_AS_NUMBER,
                UIPropertyValue::new(Data::Number(number)),
            ),
            None => self.clear_control(element, UIPropertyId::VALUE_AS_NUMBER),
        }
    }

    /// Read the paths of the files a file input holds, each a text key.
    pub fn get_files(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::FILES)
    }

    /// Read whether an element is checked.
    pub fn get_checked(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::CHECKED)
    }

    /// Write whether an element is checked.
    pub fn set_checked(&mut self, element: Entity, checked: bool) -> UICommandId {
        self.set_control(element, UIPropertyId::CHECKED, flag(checked))
    }

    /// Read whether an element is enabled.
    pub fn get_enabled(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::ENABLED)
    }

    /// Write whether an element is enabled.
    pub fn set_enabled(&mut self, element: Entity, enabled: bool) -> UICommandId {
        self.set_control(element, UIPropertyId::ENABLED, flag(enabled))
    }

    /// Read whether an element carries the HTML `hidden` attribute.
    pub fn get_hidden(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::HIDDEN)
    }

    /// Read whether an element or one of its descendants holds UI focus.
    pub fn get_focus_within(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::FOCUS_WITHIN)
    }

    /// Set or remove the HTML `hidden` attribute on an element.
    pub fn set_hidden(&mut self, element: Entity, hidden: bool) -> UICommandId {
        self.set_control(element, UIPropertyId::HIDDEN, flag(hidden))
    }

    /// Read an element's selected index.
    pub fn get_selected_index(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::SELECTED_INDEX)
    }

    /// Write an element's selected index, or clear it with `None`.
    pub fn set_selected_index(&mut self, element: Entity, index: Option<i64>) -> UICommandId {
        match index {
            Some(index) => self.set_control(
                element,
                UIPropertyId::SELECTED_INDEX,
                UIPropertyValue::new(Data::Integer(index)),
            ),
            None => self.clear_control(element, UIPropertyId::SELECTED_INDEX),
        }
    }

    /// Read an element's selected key.
    pub fn get_selected_key(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::SELECTED_KEY)
    }

    /// Write an element's selected key, or clear it with `None`.
    pub fn set_selected_key(&mut self, element: Entity, key: Option<UICollectionKey>) -> UICommandId {
        match key {
            Some(key) => self.set_control(
                element,
                UIPropertyId::SELECTED_KEY,
                UIPropertyValue::new(Data::CollectionKey(key)),
            ),
            None => self.clear_control(element, UIPropertyId::SELECTED_KEY),
        }
    }

    /// Read an element's selected keys.
    pub fn get_selected_keys(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::SELECTED_KEYS)
    }

    /// Write an element's selected keys.
    pub fn set_selected_keys(&mut self, element: Entity, keys: &[UICollectionKey]) -> UICommandId {
        let keys = self.arena.push_slice(keys);
        self.set_control(
            element,
            UIPropertyId::SELECTED_KEYS,
            UIPropertyValue::new(Data::CollectionKeyList(keys)),
        )
    }

    /// Read whether a custom presentation state is set on an element.
    pub fn get_state(&mut self, element: Entity, state: UIStateId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryGetState(UICommandTargetState {
                command,
                element: entity_to_u64(element),
                state,
            }),
        )
    }

    /// Set or clear a custom presentation state on an element.
    pub fn set_state(&mut self, element: Entity, state: UIStateId, enabled: bool) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TrySetState(UICommandTargetStateFlag {
                command,
                element: entity_to_u64(element),
                state,
                enabled: UIBool::from(enabled),
            }),
        )
    }

    /// Add or remove one class on an element.
    pub fn set_class(&mut self, element: Entity, class: &str, enabled: bool) -> UICommandId {
        let command = self.claim();
        let class = self.arena.push_str(class);
        self.push(
            command,
            UIPresentationCommandData::TrySetClass(UICommandTargetClass {
                command,
                element: entity_to_u64(element),
                class,
                enabled: UIBool::from(enabled),
            }),
        )
    }

    /// Open a popup, against `anchor` where one is named and against what the
    /// popup itself is written to open against otherwise.
    pub fn open_popup(&mut self, popup: Entity, anchor: Option<Entity>) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryOpenPopup(UICommandPopupAnchor {
                command,
                popup: entity_to_u64(popup),
                anchor: anchor.map_or(0, entity_to_u64),
            }),
        )
    }

    /// Open a popup modally (`showModal()` semantics), against `anchor` where
    /// one is named.
    pub fn open_modal(&mut self, popup: Entity, anchor: Option<Entity>) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryOpenModal(UICommandPopupAnchor {
                command,
                popup: entity_to_u64(popup),
                anchor: anchor.map_or(0, entity_to_u64),
            }),
        )
    }

    /// Close a popup, and everything it opened.
    pub fn close_popup(&mut self, popup: Entity) -> UICommandId {
        self.target(popup, UIPresentationCommandData::TryClosePopup)
    }

    /// Move focus to an element.
    pub fn focus(&mut self, element: Entity) -> UICommandId {
        self.target(element, UIPresentationCommandData::TryFocus)
    }

    /// Clear focus in a window.
    pub fn clear_focus(&mut self, window: u64) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::ClearFocus(UICommandWindow { command, window }),
        )
    }

    /// Move focus in a window.
    pub fn move_focus(&mut self, window: u64, direction: UIFocusDirection) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::MoveFocus(UICommandWindowDirection {
                command,
                window,
                direction,
            }),
        )
    }

    /// Read an element's box.
    pub fn get_element_rect(&mut self, element: Entity) -> UICommandId {
        self.get_control(element, UIPropertyId::RECT)
    }

    /// Bring an element into view through the ordinary ancestor scroll state.
    pub fn scroll_into_view(
        &mut self,
        element: Entity,
        block: UIScrollAlignment,
        inline: UIScrollAlignment,
    ) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryScrollIntoView(UICommandTargetScroll {
                command,
                element: entity_to_u64(element),
                block,
                inline,
            }),
        )
    }

    /// Read one binding slot.
    pub fn get_binding(&mut self, document_instance: UIDocumentInstanceId, binding: UIBindingId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryGetBinding(UICommandBinding {
                command,
                document_instance,
                binding,
            }),
        )
    }

    /// Write one binding slot.
    pub fn set_binding(
        &mut self,
        document_instance: UIDocumentInstanceId,
        binding: UIBindingId,
        value: UIValue,
    ) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TrySetBinding(UICommandBindingValue {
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
    pub fn record(&mut self, key: UICollectionKey, fields: &[UICollectionFieldValue]) -> UICollectionRecord {
        UICollectionRecord {
            key,
            parent: UIOptionCollectionKey::none(),
            fields: self.arena.push_slice(fields),
        }
    }

    /// Replace everything one collection holds.
    pub fn replace_collection(
        &mut self,
        document_instance: acacia_ui_api::UIDocumentInstanceId,
        collection: UICollectionId,
        records: &[UICollectionRecord],
    ) -> UICommandId {
        let command = self.claim();
        let records = self.arena.push_slice(records);
        self.push(
            command,
            UIPresentationCommandData::ReplaceCollection(UICommandCollectionRecords {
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
        document_instance: acacia_ui_api::UIDocumentInstanceId,
        collection: UICollectionId,
        changes: &[UICollectionChange],
    ) -> UICommandId {
        let command = self.claim();
        let changes = self.arena.push_slice(changes);
        self.push(
            command,
            UIPresentationCommandData::ApplyCollectionDiff(UICommandCollectionChanges {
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
        document_instance: UIDocumentInstanceId,
        updates: &[UIBindingUpdate],
    ) -> UICommandId {
        let command = self.claim();
        let updates = self.arena.push_slice(updates);
        self.push(
            command,
            UIPresentationCommandData::ApplyBindings(UICommandBindingUpdates {
                command,
                document_instance,
                updates,
            }),
        )
    }

    /// Hit test one window point.
    pub fn hit_test_window(&mut self, window: u64, window_x: f32, window_y: f32) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::HitTestWindow(UICommandHitTest {
                command,
                window,
                window_x,
                window_y,
            }),
        )
    }
}

/// A flag, as the property value that carries it.
fn flag(enabled: bool) -> UIPropertyValue {
    UIPropertyValue::new(Data::Boolean(UIBool::from(enabled)))
}

#[path = "commands/query.rs"]
mod query;
