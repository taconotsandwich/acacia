/// Names one of the game's windows for as long as the game runs.
///
/// The engine gives every window it opens an id of its own, and never gives
/// the id of a closed window to another one. A script reads ids from the
/// windows it holds and the events it receives; it cannot make one from a
/// number. The default is the primary window.
#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(u64);

impl WindowId {
    /// The window the game opens with.
    pub const PRIMARY: Self = Self(0);

    /// The id as a number, to log or to show.
    pub const fn value(self) -> u64 {
        self.0
    }

    /// Whether this is the window the game opens with.
    pub const fn is_primary(self) -> bool {
        self.0 == Self::PRIMARY.0
    }

    pub(crate) const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}
