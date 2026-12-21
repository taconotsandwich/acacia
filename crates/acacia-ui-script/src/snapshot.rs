//! The committed presentation state one frame publishes to a script.

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_events::entity_to_u64;
use acacia_ui_api::{
    UIBindingReadback, UICollectionKey, UICommandId, UICommandResult, UICustomStateEntry, UIDocumentInstanceId,
    UIElementSnapshot, UIPresentationCommand,
};

use super::arena::{UIMessageArena, arena_slice};
use super::project::UIMountMark;

/// One mounted document instance's published state.
///
/// The record set is the declared one: an element nobody declared is absent,
/// which is what keeps a snapshot a statement about what a consumer is reading
/// rather than a copy of the document.
#[derive(Debug, Clone, PartialEq)]
pub struct UIDocumentSnapshot {
    /// Canvas that holds the instance.
    pub canvas: Entity,
    /// Identity of the mounted instance.
    pub document_instance: UIDocumentInstanceId,
    /// Mount generation; changes when a reload invalidates element handles.
    pub generation: u32,
    /// Root element of the mounted document.
    pub root: Entity,
    /// Element holding keyboard focus, when one does.
    pub focused: Option<Entity>,
    /// One record per declared element, in declaration order.
    pub elements: Vec<UIElementSnapshot>,
}

/// The frame's committed presentation state, as a script reads it.
///
/// The schema is closed: the producing frame, one entry per mounted document
/// instance carrying its identity, its focused element and its declared element
/// records, and the results of the commands the frame retired. Nothing about
/// how a box was styled or laid out is copied here -- an element publishes what
/// it holds and where it ended up, not how it got there -- and the document
/// tree is not reachable from any of it.
///
/// Variable-length parts of a record (selected keys, custom states, bindings,
/// text values) name bytes in this snapshot's own arena, so a record is read
/// back through the accessors below rather than dereferenced directly.
#[derive(Default, Debug)]
pub struct UIPresentationSnapshot {
    frame: u64,
    documents: Vec<UIDocumentSnapshot>,
    results: Vec<UICommandResult>,
    arena: UIMessageArena,
    /// The declarations and the mount marks `documents` was projected from.
    declared: Vec<Entity>,
    marks: Vec<UIMountMark>,
}

impl Resource for UIPresentationSnapshot {}

impl UIPresentationSnapshot {
    /// An empty snapshot, before any frame has published one.
    pub fn new() -> Self {
        Self::default()
    }

    /// The frame that produced this snapshot.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The mounted document instances this snapshot covers.
    pub fn documents(&self) -> &[UIDocumentSnapshot] {
        &self.documents
    }

    /// The results of the commands the producing frame retired.
    pub fn command_results(&self) -> &[UICommandResult] {
        &self.results
    }

    /// The bytes every reference in this snapshot names.
    pub fn arena(&self) -> &[u8] {
        self.arena.bytes()
    }

    /// The record published for `element`, if it was declared and mounted.
    pub fn element(&self, element: Entity) -> Option<&UIElementSnapshot> {
        let bits = entity_to_u64(element);
        self.documents
            .iter()
            .find_map(|document| document.elements.iter().find(|record| record.element == bits))
    }

    /// The result the frame published for `command`, if it retired it.
    pub fn result(&self, command: UICommandId) -> Option<&UICommandResult> {
        self.results.iter().find(|result| result.command == command)
    }

    /// The keys `record` has selected.
    pub fn selected_keys(&self, record: &UIElementSnapshot) -> Vec<UICollectionKey> {
        arena_slice(self.arena.bytes(), record.selected_keys).unwrap_or_default()
    }

    /// The custom presentation states `record` publishes.
    pub fn custom_states(&self, record: &UIElementSnapshot) -> Vec<UICustomStateEntry> {
        arena_slice(self.arena.bytes(), record.custom_states).unwrap_or_default()
    }

    /// The binding slots `record` reads, with what they currently hold.
    pub fn bindings(&self, record: &UIElementSnapshot) -> Vec<UIBindingReadback> {
        arena_slice(self.arena.bytes(), record.bindings).unwrap_or_default()
    }

    /// Replace everything this snapshot publishes, answering whether a reader
    /// finds anything in it that the previous one did not say.
    ///
    /// Publishing is a whole-snapshot swap rather than an edit: a reader either
    /// sees the frame before or the frame after, never half of each. The frame
    /// number alone is not news; a retired command always is, since whoever
    /// queued it is waiting to read its result. What the documents were
    /// projected from is kept beside them, so a frame that moves none of it
    /// can keep them.
    pub(super) fn publish(
        &mut self,
        frame: u64,
        documents: Vec<UIDocumentSnapshot>,
        results: Vec<UICommandResult>,
        arena: UIMessageArena,
        declared: &[Entity],
        marks: Vec<UIMountMark>,
    ) -> bool {
        let news = !results.is_empty() || self.documents != documents || self.arena != arena;
        self.frame = frame;
        self.documents = documents;
        self.results = results;
        self.arena = arena;
        self.declared.clear();
        self.declared.extend_from_slice(declared);
        self.marks = marks;
        news
    }

    /// Whether the documents held were projected from exactly `declared`, over
    /// mounts that still carry `marks`.
    pub(super) fn projected_from(&self, declared: &[Entity], marks: &[UIMountMark]) -> bool {
        self.declared == declared && self.marks == marks
    }

    /// Publish `frame` over the documents already held, for a frame that
    /// retired no command and moved nothing they were projected from.
    ///
    /// A projection would copy out records equal to the ones a reader already
    /// holds, so the copy is skipped, and keeping them is never news. Results
    /// are still a frame's own and do not carry over.
    pub(super) fn keep(&mut self, frame: u64) {
        self.frame = frame;
        self.results.clear();
    }
}

/// The results of the commands one frame retired, held between the pass that
/// applies them and the pass that publishes them.
///
/// The two are separated by the whole style, layout and paint sequence: the
/// commands have to be applied before it so the frame shows them, and the
/// snapshot has to be published after it so the rectangles it carries are the
/// ones the elements were laid out at. This is what the results wait in
/// meanwhile, and it holds the arena their values name so nothing is copied
/// twice. The reads of geometry wait here too, unanswered: only the layout
/// the sequence produces can answer them.
///
/// It is public because it is part of the assembly, not of the reading surface:
/// a host that schedules the two passes by hand has to be able to install the
/// resource that carries results between them. Nothing outside this module can
/// put results into it or take them out.
#[derive(Default, Debug)]
pub struct UIScriptCommandResults {
    results: Vec<UICommandResult>,
    arena: UIMessageArena,
    /// The geometry reads held for the publishing pass to answer, each with
    /// how many of `results` answer commands written before it.
    reads: Vec<(usize, UIPresentationCommand)>,
}

impl Resource for UIScriptCommandResults {}

/// What a frame's command pass leaves for its publishing pass: the results,
/// the arena they name, and the geometry reads still to answer.
pub(crate) type HeldCommandResults = (
    Vec<UICommandResult>,
    UIMessageArena,
    Vec<(usize, UIPresentationCommand)>,
);

impl UIScriptCommandResults {
    /// Hold this frame's results, and the geometry reads still to answer,
    /// until the snapshot is published.
    pub(crate) fn hold(
        &mut self,
        results: Vec<UICommandResult>,
        arena: UIMessageArena,
        reads: Vec<(usize, UIPresentationCommand)>,
    ) {
        self.results = results;
        self.arena = arena;
        self.reads = reads;
    }

    /// Take what is held, leaving nothing behind. A frame that queued no
    /// commands publishes no results, rather than the previous frame's.
    pub(crate) fn take(&mut self) -> HeldCommandResults {
        (
            core::mem::take(&mut self.results),
            core::mem::take(&mut self.arena),
            core::mem::take(&mut self.reads),
        )
    }
}
