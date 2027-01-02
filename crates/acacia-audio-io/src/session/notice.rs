use acacia_audio_clock::AudioSessionState;

/// The platform event responsible for a session transition and its recovery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioSessionReason {
    #[default]
    Unknown = 0,
    Interruption = 1,
    AppSuspended = 2,
    MicrophoneMuted = 3,
    RouteUnavailable = 4,
    MediaServicesLost = 5,
    MediaServicesReset = 6,
    AudioFocus = 7,
    BrowserSuspended = 8,
    BrowserFailure = 9,
    DeviceFailure = 10,
    /// The active route changed; native streams will renegotiate their formats.
    RouteChanged = 11,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioSessionRecovery {
    #[default]
    NotAttempted = 0,
    Pending = 1,
    Succeeded = 2,
    Failed = 3,
}

/// A retained transition; its reason and recovery result do not change when
/// later platform events arrive before the application drains its notices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioSessionChange {
    pub state: AudioSessionState,
    pub reason: AudioSessionReason,
    pub recovery: AudioSessionRecovery,
}

/// Scripts read each transition as an event of this type.
impl acacia_ecs::Event for AudioSessionChange {}
