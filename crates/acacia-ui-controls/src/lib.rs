//! Headless widget math shared by the runtime UI kit (`acacia-ui`) and the
//! Slint editor (`acacia-editor-shell`): the pure control and edit reducers and
//! the state they operate on. No engine types beyond the text crate's edit
//! geometry, so both front-ends map pointers, edit text and format values
//! through one implementation.

pub mod choice;
pub mod field;
pub mod follow_scroll;
mod format;
pub mod pointer;
pub mod preview;
mod progress;
pub mod radio;
mod range;
mod scrub;
mod slider;
pub mod value_edit;

pub use format::{format_canonical, format_display, parse_value};
pub use progress::{progress_display, ProgressDisplay};
pub use radio::{RadioMember, RadioPress};
pub use range::normalize;
pub use scrub::linear_value;
pub use slider::{
    fraction_from_pointer, fraction_of_value, step_value, value_at_fraction, value_from_pointer,
    StepOp,
};

mod ruler;
mod tree;
pub use ruler::ruler_ticks;
pub use tree::{tree_drop_target, TreeDropTarget, TreeDropZone};

mod time_span;
pub use time_span::{drag_time_span, TimeSpan, TimeSpanDrag};
