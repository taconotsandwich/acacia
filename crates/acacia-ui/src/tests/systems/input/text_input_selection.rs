// A field's caret and what it has selected are one state. A press collapses it
// where the pointer landed, holding the button drags the other end out of that
// press, and shifted navigation moves the same end from the keyboard. These
// tests close the loop between the two directions of the mapping: the position
// a click names is read back from the caret the field painted, so a caret that
// paints in one place and hits in another fails here.

/// Where the pointer rests while the keyboard drives: inside the field, so a
/// stray hover never moves focus off it.
pub(in crate::systems) const IN_FIELD: [f32; 2] = [20.0, 14.0];
pub(in crate::systems) const EDIT_ACCELERATOR: &str = if cfg!(target_os = "macos") {
    "MetaLeft"
} else {
    "ControlLeft"
};
