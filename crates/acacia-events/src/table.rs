//! Declarative engine event table tying `(EventId, EventPhase)` to `ValueShape`
//! and payload schemas across all domain blocks.

use acacia_value::ValueShape;

use crate::ids::{EventBlock, EventId, EventPhase};

/// Schema discriminant for typed views decoded alongside canonical [`ValueShape`].
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventPayloadKind {
    // Shared / UI action schemas.
    None = 0,
    UiMount = 1,
    UiPointer = 2,
    UiScroll = 3,
    UiPinch = 4,
    UiFocus = 5,
    UiValue = 6,
    UiCommand = 7,
    UiDrag = 8,
    UiPopup = 9,
    UiWheel = 11,

    // Core (`0x0000`)
    CoreLifecycle = 10,

    // Input (`0x0100`)
    InputAction = 20,
    InputDevice = 21,
    InputUnpairedDeviceUse = 22,
    InputSchemeChanged = 23,
    InputRebind = 24,

    // Physics (`0x0200` / `0x0300`)
    Collision2D = 30,
    Trigger2D = 31,
    JointBroken2D = 32,
    Collision3D = 33,
    Trigger3D = 34,
    JointBroken3D = 35,

    // Tween (`0x0400`)
    TweenCompleted = 40,
    TweenTerminated = 41,
    TweenCallback = 42,
    TweenOutput = 43,
    TweenRelease = 44,
    TweenObserver = 45,

    // Animation & Timeline (`0x0600`)
    AnimationTag = 60,
    Animator2DFinished = 61,
    TimelineMarker = 62,
    TimelineFinished = 63,

    // Audio (`0x0700`)
    AudioMarker = 70,
    AudioBeat = 71,
    AudioBar = 72,
    AudioSubdivision = 73,
    AudioProgrammerRequest = 74,
    AudioEventStopped = 75,
    AudioDeviceListChanged = 76,
    AudioInputDeviceLost = 77,
    AudioInputPermission = 78,
    AudioOutputDeviceState = 79,
    AudioSessionStateChanged = 80,
    AudioConcurrencyDecision = 81,

    // Particles (`0x0800`)
    ParticleDeath2D = 90,
    ParticleCollision2D = 91,
    ParticleFinished2D = 92,
    ParticleDeath3D = 93,
    ParticleCollision3D = 94,
    ParticleFinished3D = 95,

    // Video & Net (`0x0900`)
    VideoLifecycle = 100,
    VideoError = 101,
    NetConnected = 102,
    NetDisconnected = 103,
    NetError = 104,
}

/// One row of [`ENGINE_EVENT_TABLE`]: a legal `(id, phase)` pair and its payload shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventTableRow {
    pub id: EventId,
    pub phase: EventPhase,
    pub shape: ValueShape,
    pub payload: EventPayloadKind,
}

const fn row(id: EventId, phase: EventPhase, shape: ValueShape, payload: EventPayloadKind) -> EventTableRow {
    EventTableRow {
        id,
        phase,
        shape,
        payload,
    }
}

/// Closed specification of every legal `(EventId, EventPhase)` pair published
/// through [`crate::EngineEventQueue`].
///
/// The UI block (`0x0500..=0x05FF`) preserves `UI_EVENT_TABLE` verbatim at
/// `0x0500 + UiEventId`. Reserved ID (`UI_LOAD = 0x0512`)
/// carries no active row until enabled.
pub const ENGINE_EVENT_TABLE: &[EventTableRow] = {
    use EventId as Id;
    use EventPayloadKind as Kind;
    use EventPhase::{Cancel, End, Start, Update};
    use ValueShape as S;
    &[
        // 0x0000..=0x00FF: Core / App lifecycle
        row(Id::APP_QUIT, End, S::Bool, Kind::CoreLifecycle),
        row(Id::APP_FOCUS_GAINED, Start, S::Bool, Kind::CoreLifecycle),
        row(Id::APP_FOCUS_LOST, End, S::Bool, Kind::CoreLifecycle),
        // 0x0100..=0x01FF: Input
        row(Id::INPUT_ACTION, Start, S::List, Kind::InputAction),
        row(Id::INPUT_ACTION, Update, S::List, Kind::InputAction),
        row(Id::INPUT_ACTION, Cancel, S::List, Kind::InputAction),
        row(Id::INPUT_DEVICE_CONNECTED, Start, S::List, Kind::InputDevice),
        row(Id::INPUT_DEVICE_DISCONNECTED, End, S::List, Kind::InputDevice),
        row(
            Id::INPUT_UNPAIRED_DEVICE_USE,
            End,
            S::List,
            Kind::InputUnpairedDeviceUse,
        ),
        row(Id::INPUT_SCHEME_CHANGED, End, S::List, Kind::InputSchemeChanged),
        row(Id::INPUT_REBIND, End, S::List, Kind::InputRebind),
        row(Id::INPUT_REBIND, Cancel, S::List, Kind::InputRebind),
        row(Id::INPUT_ACTION_ACTUATED, Update, S::List, Kind::InputAction),
        // 0x0200..=0x02FF: Physics 2D
        row(Id::PHYSICS2D_COLLISION, Start, S::List, Kind::Collision2D),
        row(Id::PHYSICS2D_COLLISION, Update, S::List, Kind::Collision2D),
        row(Id::PHYSICS2D_COLLISION, End, S::List, Kind::Collision2D),
        row(Id::PHYSICS2D_TRIGGER, Start, S::List, Kind::Trigger2D),
        row(Id::PHYSICS2D_TRIGGER, Update, S::List, Kind::Trigger2D),
        row(Id::PHYSICS2D_TRIGGER, End, S::List, Kind::Trigger2D),
        row(Id::PHYSICS2D_JOINT_BROKEN, End, S::List, Kind::JointBroken2D),
        // 0x0300..=0x03FF: Physics 3D
        row(Id::PHYSICS3D_COLLISION, Start, S::List, Kind::Collision3D),
        row(Id::PHYSICS3D_COLLISION, Update, S::List, Kind::Collision3D),
        row(Id::PHYSICS3D_COLLISION, End, S::List, Kind::Collision3D),
        row(Id::PHYSICS3D_TRIGGER, Start, S::List, Kind::Trigger3D),
        row(Id::PHYSICS3D_TRIGGER, Update, S::List, Kind::Trigger3D),
        row(Id::PHYSICS3D_TRIGGER, End, S::List, Kind::Trigger3D),
        row(Id::PHYSICS3D_JOINT_BROKEN, End, S::List, Kind::JointBroken3D),
        // 0x0400..=0x04FF: Tween
        row(Id::TWEEN_COMPLETED, End, S::List, Kind::TweenCompleted),
        row(Id::TWEEN_TERMINATED, End, S::List, Kind::TweenTerminated),
        row(Id::TWEEN_TERMINATED, Cancel, S::List, Kind::TweenTerminated),
        row(Id::TWEEN_CALLBACK, End, S::List, Kind::TweenCallback),
        row(Id::TWEEN_CALLBACK, Cancel, S::List, Kind::TweenCallback),
        row(Id::TWEEN_OUTPUT, Update, S::List, Kind::TweenOutput),
        row(Id::TWEEN_OUTPUT, End, S::List, Kind::TweenOutput),
        row(Id::TWEEN_RELEASE, End, S::Id, Kind::TweenRelease),
        row(Id::TWEEN_OBSERVER, End, S::List, Kind::TweenObserver),
        row(Id::TWEEN_OBSERVER, Cancel, S::List, Kind::TweenObserver),
        // 0x0500..=0x05FF: UI (53 rows; Load = 0x0512 reserved)
        row(Id::UI_MOUNT, Start, S::Int, Kind::UiMount),
        row(Id::UI_MOUNT, End, S::Int, Kind::UiMount),
        row(Id::UI_HOVER, Start, S::List, Kind::UiPointer),
        row(Id::UI_HOVER, Update, S::List, Kind::UiPointer),
        row(Id::UI_HOVER, End, S::List, Kind::UiPointer),
        row(Id::UI_PRESS, Start, S::List, Kind::UiPointer),
        row(Id::UI_PRESS, End, S::List, Kind::UiPointer),
        row(Id::UI_PRESS, Cancel, S::List, Kind::UiPointer),
        row(Id::UI_CLICK, End, S::List, Kind::UiPointer),
        row(Id::UI_SCROLL, Update, S::Vec2, Kind::UiScroll),
        row(Id::UI_SCROLL, End, S::Bool, Kind::None),
        row(Id::UI_PAN, Start, S::List, Kind::UiPointer),
        row(Id::UI_PAN, Update, S::List, Kind::UiPointer),
        row(Id::UI_PAN, End, S::List, Kind::UiPointer),
        row(Id::UI_PAN, Cancel, S::List, Kind::UiPointer),
        row(Id::UI_PINCH, Start, S::List, Kind::UiPinch),
        row(Id::UI_PINCH, Update, S::List, Kind::UiPinch),
        row(Id::UI_PINCH, End, S::List, Kind::UiPinch),
        row(Id::UI_PINCH, Cancel, S::List, Kind::UiPinch),
        row(Id::UI_FOCUS, Start, S::Id, Kind::UiFocus),
        row(Id::UI_FOCUS, End, S::Id, Kind::UiFocus),
        row(Id::UI_CHANGE, End, S::List, Kind::UiValue),
        row(Id::UI_COMMAND, End, S::List, Kind::UiCommand),
        row(Id::UI_SUBMIT, End, S::List, Kind::UiCommand),
        row(Id::UI_SUBMIT, Cancel, S::List, Kind::UiCommand),
        row(Id::UI_DRAG, Start, S::List, Kind::UiDrag),
        row(Id::UI_DRAG, Update, S::List, Kind::UiDrag),
        row(Id::UI_DRAG, End, S::List, Kind::UiDrag),
        row(Id::UI_DRAG, Cancel, S::List, Kind::UiDrag),
        row(Id::UI_DRAG_OVER, Start, S::List, Kind::UiDrag),
        row(Id::UI_DRAG_OVER, Update, S::List, Kind::UiDrag),
        row(Id::UI_DRAG_OVER, End, S::List, Kind::UiDrag),
        row(Id::UI_DRAG_OVER, Cancel, S::List, Kind::UiDrag),
        row(Id::UI_POPUP, Start, S::List, Kind::UiPopup),
        row(Id::UI_POPUP, End, S::List, Kind::UiPopup),
        row(Id::UI_KEY, Start, S::List, Kind::UiValue),
        row(Id::UI_KEY, End, S::List, Kind::UiValue),
        row(Id::UI_KEY, Cancel, S::List, Kind::UiValue),
        row(Id::UI_TRANSITION, Start, S::Bool, Kind::None),
        row(Id::UI_TRANSITION, End, S::Bool, Kind::None),
        row(Id::UI_TRANSITION, Cancel, S::Bool, Kind::None),
        row(Id::UI_ANIMATION, Start, S::Bool, Kind::None),
        row(Id::UI_ANIMATION, Update, S::Bool, Kind::None),
        row(Id::UI_ANIMATION, End, S::Bool, Kind::None),
        row(Id::UI_ANIMATION, Cancel, S::Bool, Kind::None),
        row(Id::UI_LAYOUT, End, S::Bool, Kind::None),
        row(Id::UI_INPUT, End, S::List, Kind::UiValue),
        row(Id::UI_INPUT, Cancel, S::List, Kind::UiValue),
        row(Id::UI_DOUBLE_CLICK, End, S::List, Kind::UiPointer),
        row(Id::UI_CONTEXT_MENU, End, S::List, Kind::UiPointer),
        row(Id::UI_WHEEL, End, S::List, Kind::UiWheel),
        row(Id::UI_FOCUS_IN, End, S::Id, Kind::UiFocus),
        row(Id::UI_FOCUS_OUT, End, S::Id, Kind::UiFocus),
        row(Id::UI_RESET, End, S::Bool, Kind::None),
        // 0x0600..=0x06FF: Animation & Timeline
        row(Id::ANIMATION_TAG, Start, S::List, Kind::AnimationTag),
        row(Id::ANIMATION_TAG, End, S::List, Kind::AnimationTag),
        row(Id::ANIMATOR2D_FINISHED, End, S::Asset, Kind::Animator2DFinished),
        row(Id::TIMELINE_MARKER, End, S::List, Kind::TimelineMarker),
        row(Id::TIMELINE_FINISHED, End, S::Asset, Kind::TimelineFinished),
        // 0x0700..=0x07FF: Audio
        row(Id::AUDIO_MARKER, End, S::List, Kind::AudioMarker),
        row(Id::AUDIO_BEAT, End, S::List, Kind::AudioBeat),
        row(Id::AUDIO_BAR, End, S::List, Kind::AudioBar),
        row(Id::AUDIO_SUBDIVISION, End, S::List, Kind::AudioSubdivision),
        row(Id::AUDIO_PROGRAMMER_REQUEST, End, S::List, Kind::AudioProgrammerRequest),
        row(Id::AUDIO_EVENT_STOPPED, End, S::List, Kind::AudioEventStopped),
        row(
            Id::AUDIO_DEVICE_LIST_CHANGED,
            End,
            S::List,
            Kind::AudioDeviceListChanged,
        ),
        row(Id::AUDIO_INPUT_DEVICE_LOST, End, S::Id, Kind::AudioInputDeviceLost),
        row(Id::AUDIO_INPUT_PERMISSION, End, S::Int, Kind::AudioInputPermission),
        row(
            Id::AUDIO_OUTPUT_DEVICE_CHANGED,
            End,
            S::Bool,
            Kind::AudioOutputDeviceState,
        ),
        row(
            Id::AUDIO_OUTPUT_DEVICE_FAILED,
            End,
            S::Bool,
            Kind::AudioOutputDeviceState,
        ),
        row(
            Id::AUDIO_SESSION_STATE_CHANGED,
            End,
            S::List,
            Kind::AudioSessionStateChanged,
        ),
        row(
            Id::AUDIO_CONCURRENCY_DECISION,
            End,
            S::List,
            Kind::AudioConcurrencyDecision,
        ),
        // 0x0800..=0x08FF: Particles 2D & 3D
        row(Id::PARTICLE_DEATH_2D, End, S::List, Kind::ParticleDeath2D),
        row(Id::PARTICLE_COLLISION_2D, End, S::List, Kind::ParticleCollision2D),
        row(Id::PARTICLE_FINISHED_2D, End, S::Id, Kind::ParticleFinished2D),
        row(Id::PARTICLE_DEATH_3D, End, S::List, Kind::ParticleDeath3D),
        row(Id::PARTICLE_COLLISION_3D, End, S::List, Kind::ParticleCollision3D),
        row(Id::PARTICLE_FINISHED_3D, End, S::Id, Kind::ParticleFinished3D),
        // 0x0900..=0x09FF: Video & Net
        row(Id::VIDEO_SOURCE_LOADING, Start, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_SOURCE_REPLACED, End, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_READY, Start, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_STARTED, Start, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_PAUSED, Start, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_STOPPED, End, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_SEEK_COMPLETED, End, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_ENDED, End, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_LOOPED, End, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_STALLED, Update, S::List, Kind::VideoLifecycle),
        row(Id::VIDEO_ERROR, Cancel, S::List, Kind::VideoError),
        row(Id::NET_CONNECTED, Start, S::List, Kind::NetConnected),
        row(Id::NET_DISCONNECTED, End, S::List, Kind::NetDisconnected),
        row(Id::NET_ERROR, Cancel, S::List, Kind::NetError),
    ]
};

/// Returns the [`EventTableRow`] registered for `(id, phase)`, if any.
pub const fn lookup_event_row(id: EventId, phase: EventPhase) -> Option<&'static EventTableRow> {
    let mut i = 0;
    while i < ENGINE_EVENT_TABLE.len() {
        let candidate = &ENGINE_EVENT_TABLE[i];
        if candidate.id.0 == id.0 && candidate.phase as u8 == phase as u8 {
            return Some(candidate);
        }
        i += 1;
    }
    None
}

/// Human-readable domain block name for diagnostics.
pub const fn domain_block_name(block_base: u16) -> &'static str {
    match block_base {
        EventBlock::CORE => "Core",
        EventBlock::INPUT => "Input",
        EventBlock::PHYSICS2D => "Physics2D",
        EventBlock::PHYSICS3D => "Physics3D",
        EventBlock::TWEEN => "Tween",
        EventBlock::UI => "UI",
        EventBlock::ANIMATION => "Animation",
        EventBlock::AUDIO => "Audio",
        EventBlock::PARTICLES => "Particles",
        EventBlock::VIDEO_NET => "VideoNet",
        _ => "Unknown",
    }
}
