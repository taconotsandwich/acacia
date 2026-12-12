//! What a mounted instance remembers about the interactions in flight on it.
//!
//! Input reads each frame's pointers and keys and decides what they mean, but
//! a drag, a gesture or a typed field outlives the frame that started it, and
//! the tree that holds it is the mounted instance. The state lives here, beside
//! the instance that stores it; what it means stays with input.

use acacia_ui_api::{UiActionModifiers, UiElementId, UiPointerFacts, UiPointerId};
use acacia_ui_text::TextSelection;

/// What one canvas's drag is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DragState {
    /// Nothing is being carried.
    #[default]
    Resting,
    /// A pointer is down on a drag source and has not yet travelled far enough
    /// to be carrying it.
    Pressed {
        pointer: UiPointerId,
        /// Element the press landed on, or the nearest drag source above it.
        source: u32,
        /// Where the press landed, in logical window units.
        origin: [f32; 2],
    },
    /// A drag is in flight.
    Dragging {
        /// Element the drag started from.
        source: u32,
        /// The compatible drop target under the pointer, when it is over one.
        target: Option<u32>,
        /// Where the pointer was last seen, holding no movement of its own, so
        /// a drag the window stops reporting still cancels where it left off.
        facts: UiPointerFacts,
    },
}

/// The focused field someone has typed into, and the text its binding asked it
/// to show since.
///
/// Typing into a Slint field ends its binding, and the field takes its bound
/// text again only while it is not focused, so what a person typed -- and
/// committed -- stays as they typed it until they leave the field. A binding
/// written meanwhile waits here instead of replacing it. A focused field
/// nobody has typed into still follows its binding, as Slint's does.
pub(crate) struct TypedField {
    pub control: u32,
    pub bound: Option<String>,
}

/// A field whose selection something moved since selection changes were last
/// published, and where the selection stood before the first move.
///
/// A selection is published once for all the moves between two flushes, and
/// only when it ends somewhere other than where it started. One an edit moved
/// is not published at all: the text change the edit publishes already says
/// the caret went with the text.
pub(crate) struct PendingTextSelection {
    pub control: u32,
    pub id: UiElementId,
    pub before: TextSelection,
    pub edited: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SplitGrab {
    pub pointer: UiPointerId,
    pub element: UiElementId,
    pub offset: f32,
    pub initial_value: f32,
}

/// What the focused text field held when it last committed, which its next
/// `change` is measured against.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusedFieldCommit {
    pub control: u32,
    pub committed_text: String,
    pub committed_number: Option<f32>,
}

/// A text field's commit: the text and the number that differ from its last
/// one, each published as `change`.
#[derive(Clone, Debug)]
pub struct FieldCommit {
    pub control: u32,
    pub source: crate::UiActionSource,
    pub text: Option<String>,
    pub number: Option<f32>,
}

/// The value a range slider held when a primary press started dragging it;
/// the release publishes `change` only when the drag moved it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderDragCommit {
    pub control: u32,
    pub pointer: UiPointerId,
    pub initial_value: f32,
}

/// What a cancelable event goes on to do, held until the scripts that hear
/// it have had their frame.
///
/// DOM dispatch runs an event's listeners before its default action, and
/// skips the default when a listener canceled the event (DOM §2.9, §2.10).
/// Listeners here are scripts, which run in `Update` after input published
/// the event, so a default a listener could cancel waits on the canvas for
/// them instead of running where the event was published.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldDefault {
    /// The sequences of the records the events this default follows were
    /// published under. A cancel naming any of them cancels it.
    pub events: Vec<std::ops::Range<u64>>,
    /// Whether a listener canceled it.
    pub canceled: bool,
    /// The modifier keys its events carried.
    pub modifiers: UiActionModifiers,
    /// What it does when no listener canceled it.
    pub action: DefaultAction,
}

/// A default action a listener can cancel.
#[derive(Clone, Debug, PartialEq)]
pub enum DefaultAction {
    /// A click's activation behaviour: invoke `target` as the click would.
    Activate {
        target: UiElementId,
        /// The clicking pointer; none for a click keys or assistive
        /// technology made.
        pointer: Option<PointerActivation>,
        /// The checkedness the click changed as it was dispatched, which a
        /// cancel puts back.
        pre_activation: Option<PreActivation>,
    },
    /// Activate the focused element keys activate (`keydown`'s default, or
    /// `keyup`'s for Space): a `click` at it when HTML fires one, then its
    /// activation behaviour.
    KeyActivate { target: UiElementId, click: bool },
    /// Submit a field's form implicitly (HTML §4.10.21.2), the default of
    /// Enter in the field.
    ImplicitSubmit { field: UiElementId },
    /// Type `text` and make `edits` in the text field focused when it runs,
    /// the default of the `keydown` of a key that types or edits: browsers
    /// type into the element focused once that `keydown`'s listeners ran.
    /// What an IME composition commits is no key's default, and never held.
    TypeText {
        text: String,
        edits: acacia_ui_text::TextEditKeys,
    },
    /// Close the popup a button inside it submitted.
    SubmitPopup { popup: UiElementId },
    /// Reset a form (HTML §4.10.21.4).
    ResetForm { form: UiElementId },
    /// Run a built-in command (HTML §4.10.6) that `invoker` names at `target`.
    RunCommand {
        invoker: UiElementId,
        target: UiElementId,
        command: String,
    },
}

/// Where a click's pointer stood when it activated an element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerActivation {
    /// Where the pointer was on the canvas, when it was on it.
    pub position: Option<[f32; 2]>,
    /// Whether its press began on a tree row's disclosure.
    pub pressed_disclosure: bool,
}

/// The checkedness a click changes before its listeners hear it, and puts
/// back when one cancels it (HTML §4.10.5.5, legacy-pre-activation and
/// legacy-canceled-activation behaviour).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreActivation {
    /// A checkbox the click flipped, and whether it was checked before.
    Toggle { control: UiElementId, was_checked: bool },
    /// A radio the click checked, and the member of its group that was
    /// checked before, if one was.
    Radio {
        control: UiElementId,
        previous: Option<UiElementId>,
    },
}

impl super::MountedUiInstance {
    /// Cancel the held default whose events published the record `sequence`,
    /// as a listener's `preventDefault()` does. Answers whether that canceled
    /// a default: a record no held default follows, or one whose default was
    /// already canceled, cancels nothing.
    pub fn prevent_default(&mut self, sequence: u64) -> bool {
        self.held_defaults
            .iter_mut()
            .find(|held| held.events.iter().any(|events| events.contains(&sequence)))
            .is_some_and(|held| !std::mem::replace(&mut held.canceled, true))
    }
}
