//! What a mounted instance remembers about the interactions in flight on it.

use acacia_core::Entity;
use acacia_text::TextSelection;
use acacia_ui_api::{UIActionModifiers, UIElementId, UIPointerFacts, UIPointerId};

/// What one canvas's drag is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DragState {
    /// Nothing is being carried.
    #[default]
    Resting,
    /// A pointer is down on a drag source and has not yet travelled far enough
    /// to be carrying it.
    Pressed {
        pointer: UIPointerId,
        /// Element the press landed on, or the nearest drag source above it.
        source: Entity,
        /// Where the press landed, in logical window units.
        origin: [f32; 2],
    },
    /// A drag is in flight.
    Dragging {
        /// Element the drag started from.
        source: Entity,
        /// The compatible drop target under the pointer, when it is over one.
        target: Option<Entity>,
        /// Where the pointer was last seen, holding no movement of its own.
        facts: UIPointerFacts,
    },
}

/// The focused field someone has typed into, and the text its binding asked it
/// to show since.
pub(crate) struct TypedField {
    pub control: Entity,
    pub bound: Option<String>,
}

/// A field whose selection something moved since selection changes were last
/// published, and where the selection stood before the first move.
pub(crate) struct PendingTextSelection {
    pub control: Entity,
    pub id: UIElementId,
    pub before: TextSelection,
    pub edited: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct SplitGrab {
    pub pointer: UIPointerId,
    pub element: UIElementId,
    pub offset: f32,
    pub initial_value: f32,
}

/// What the focused text field held when it last committed, which its next
/// `change` is measured against.
#[derive(Clone, Debug, PartialEq)]
pub struct FocusedFieldCommit {
    pub control: Entity,
    pub committed_text: String,
    pub committed_number: Option<f32>,
}

/// A text field's commit: the text and the number that differ from its last
/// one, each published as `change`.
#[derive(Clone, Debug)]
pub struct FieldCommit {
    pub control: Entity,
    pub source: crate::UIActionSource,
    pub text: Option<String>,
    pub number: Option<f32>,
}

/// The value a range slider held when a primary press started dragging it;
/// the release publishes `change` only when the drag moved it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderDragCommit {
    pub control: Entity,
    pub pointer: UIPointerId,
    pub initial_value: f32,
}

/// A default waiting on a pending event in the current dispatch run.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldDefault {
    pub event: u64,
    /// The modifier keys its events carried.
    pub modifiers: UIActionModifiers,
    /// What it does when no listener canceled it.
    pub action: DefaultAction,
}

/// A default action a listener can cancel.
#[derive(Clone, Debug, PartialEq)]
pub enum DefaultAction {
    /// A click's activation behaviour: invoke `target` as the click would.
    Activate {
        target: UIElementId,
        /// The clicking pointer; none for a click keys or assistive
        /// technology made.
        pointer: Option<PointerActivation>,
        /// Facts for a label's pending click at its control.
        label_click: Option<acacia_ui_api::UIPointerFacts>,
        /// The checkedness the click changed as it was dispatched, which a
        /// cancel puts back.
        pre_activation: Option<PreActivation>,
    },
    /// Submit a field's form implicitly (HTML §4.10.21.2), the default of
    /// Enter in the field.
    ImplicitSubmit { field: UIElementId },
    /// Close the popup a button inside it submitted.
    SubmitPopup { popup: UIElementId },
    /// Reset a form (HTML §4.10.21.4).
    ResetForm { form: UIElementId },
    /// Run a built-in command (HTML §4.10.6) that `invoker` names at `target`.
    RunCommand {
        invoker: UIElementId,
        target: UIElementId,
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
/// back when one cancels it (HTML §4.10.5.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreActivation {
    /// A checkbox the click flipped, and whether it was checked before.
    Toggle { control: UIElementId, was_checked: bool },
    /// A radio the click checked, and the member of its group that was
    /// checked before, if one was.
    Radio {
        control: UIElementId,
        previous: Option<UIElementId>,
    },
}
