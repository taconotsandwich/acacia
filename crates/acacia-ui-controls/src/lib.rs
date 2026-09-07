//! Headless widget math shared by the runtime UI kit (`acacia-ui`) and the
//! Slint editor (`acacia-editor-shell`): the pure control and edit reducers and
//! the state they operate on. No engine types beyond the text crate's edit
//! geometry, so both front-ends map pointers, edit text and format values
//! through one implementation.

mod format;
mod progress;
pub mod radio;
mod range;
mod scrub;
mod slider;
pub mod text;

pub use format::{format_canonical, format_display, parse_value};
pub use progress::{progress_display, ProgressDisplay};
pub use radio::{RadioMember, RadioPress};
pub use range::normalize;
pub use scrub::linear_value;
pub use slider::{
    fraction_from_pointer, fraction_of_value, step_value, value_at_fraction, value_from_pointer,
    StepOp,
};
pub use text::{
    accepted_paste, apply_clipboard_action, apply_text_edit, clamp_grapheme_boundary, mask_text,
    masked_offset, numeric_draft, placeholder_display, unmasked_offset, ClipboardAction,
    ClipboardEdit, HistoryStep, TextComposition, TextEditHistory, TextEditKeys, TextEditKind,
    TextEditSnapshot, TextFieldChange, TextFieldOp, TextFieldPolicy, TextFieldState, TextSelection,
    TEXT_UNDO_DEPTH,
};
