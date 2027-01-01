// Which window a canvas is drawn on, and what naming a second window does to
// the order the first one draws in. Every mounted canvas paints into one
// shared draw list, whatever window it belongs to; the window it names travels
// on its draw entry, and a render pass draws only the entries naming the
// window being drawn. So the partition carries two claims at once -- what one
// window draws never reaches another, and what a window draws stays in the
// order it was authored in, whatever else is mounted beside it.
//
// The partition landed before this branch (3c1ae9ec81). These are the tests
// its three claims ask for, across all three canvas kinds.

/// A window that is not the primary one.
pub const SECOND_WINDOW: acacia_core::WindowId = acacia_core::engine::window_id_from_raw(1);
