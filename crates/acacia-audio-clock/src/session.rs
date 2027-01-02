/// Operating-system ownership of audio, independent of the application's mixer pause.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioSessionState {
    #[default]
    Active = 0,
    Interrupted = 1,
    ResumeRequired = 2,
    Resuming = 3,
    /// The platform's media service is unavailable; wait for its reset notice.
    Unavailable = 4,
}
