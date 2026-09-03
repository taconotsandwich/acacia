//! The shapes a window's pointer takes.

/// The shape a window's pointer takes.
///
/// This is the engine's own closed set rather than a backend's: a backend maps
/// it onto whatever its platform calls the same shapes, so nothing above the
/// backend names a platform cursor. `Hidden` is one of the shapes, not the
/// absence of one, so a single decision covers everything the pointer looks
/// like -- and a window whose pointer is hidden for another reason keeps it
/// hidden, because only a change into or out of `Hidden` touches visibility.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WindowCursorIcon {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    Grab,
    Grabbing,
    NotAllowed,
    Wait,
    Progress,
    Help,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    ColResize,
    RowResize,
    Hidden,
}
