/// State of the most recently requested graph replacement. Rejection leaves
/// the previous graph active; an ordinary voice stop can end an active change.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum AudioGraphReplacementState {
    #[default]
    Idle = 0,
    Pending = 1,
    Active = 2,
    Complete = 3,
    Rejected = 4,
}

impl AudioGraphReplacementState {
    pub(crate) fn read(value: u8) -> Self {
        match value {
            1 => Self::Pending,
            2 => Self::Active,
            3 => Self::Complete,
            4 => Self::Rejected,
            _ => Self::Idle,
        }
    }
}
