// -----------------------------------------------------------------------
// Derived scrollbars.
//
// A scrollbar is derived from the same area a wheel is routed against and is
// no part of the document. These cover what is drawn, where the thumb sits,
// what a pointer on one does, what a pointer on one is kept from doing, and
// what `overflow` and `scrollbar-width` decide.
// -----------------------------------------------------------------------

/// Report one pointer frame and route it, without repainting.
pub fn pointer_at(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    drive_window_pointer(world, position, buttons);
    route_frame(world);
}
