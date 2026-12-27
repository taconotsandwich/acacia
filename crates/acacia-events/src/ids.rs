//! Event identifiers, 256-ID domain blocks, and canonical phases.

use serde::{Deserialize, Serialize};

/// Number of IDs reserved per domain block.
pub const EVENT_BLOCK_STRIDE: u16 = 256;

/// Number of domain block slots tracked by the 16-bit domain mask (`0..=15`).
pub const MAX_EVENT_BLOCKS: usize = 16;

/// Base addresses of each 256-ID event domain block.
pub struct EventBlock;

impl EventBlock {
    /// Core and application lifecycle (`0x0000..=0x00FF`).
    pub const CORE: u16 = 0x0000;
    /// Input actions, devices, scheme changes, rebinds (`0x0100..=0x01FF`).
    pub const INPUT: u16 = 0x0100;
    /// 2D physics collisions, triggers, joint breaks (`0x0200..=0x02FF`).
    pub const PHYSICS2D: u16 = 0x0200;
    /// 3D physics collisions, triggers, broken joints (`0x0300..=0x03FF`).
    pub const PHYSICS3D: u16 = 0x0300;
    /// Tween completions, terminations, callbacks, outputs (`0x0400..=0x04FF`).
    pub const TWEEN: u16 = 0x0400;
    /// Semantic UI actions (`0x0500..=0x05FF`).
    pub const UI: u16 = 0x0500;
    /// Animation tags, SpriteAnimator finished, Timeline markers/finished (`0x0600..=0x06FF`).
    pub const ANIMATION: u16 = 0x0600;
    /// Audio notices (`0x0700..=0x07FF`).
    pub const AUDIO: u16 = 0x0700;
    /// Particles 2D and 3D events (`0x0800..=0x08FF`).
    pub const PARTICLES: u16 = 0x0800;
    /// Video and networking events (`0x0900..=0x09FF`).
    pub const VIDEO_NET: u16 = 0x0900;

    /// Bitmask selecting the block containing `id`.
    pub const fn mask_for(id: EventId) -> u32 {
        let block = Self::index(id);
        if block < 32 { 1u32 << block } else { 0 }
    }

    /// 0-based block index (`id >> 8`).
    pub const fn index(id: EventId) -> usize {
        (id.0 >> 8) as usize
    }

    /// Base address of `id`'s 256-ID block (`id & 0xFF00`).
    pub const fn base(id: EventId) -> u16 {
        id.0 & 0xFF00
    }

    /// Local offset within `id`'s 256-ID block (`(id & 0x00FF) as u8`).
    pub const fn offset(id: EventId) -> u8 {
        (id.0 & 0x00FF) as u8
    }

    /// Bitmask enabling every block (`0..=31`).
    pub const ALL_MASK: u32 = u32::MAX;
    /// Bitmask selecting `CORE` (`0x0000`).
    pub const CORE_MASK: u32 = 1u32 << 0;
    /// Bitmask selecting `INPUT` (`0x0100`).
    pub const INPUT_MASK: u32 = 1u32 << 1;
    /// Bitmask selecting `PHYSICS2D` (`0x0200`).
    pub const PHYSICS2D_MASK: u32 = 1u32 << 2;
    /// Bitmask selecting `PHYSICS3D` (`0x0300`).
    pub const PHYSICS3D_MASK: u32 = 1u32 << 3;
    /// Bitmask selecting `TWEEN` (`0x0400`).
    pub const TWEEN_MASK: u32 = 1u32 << 4;
    /// Bitmask selecting `UI` (`0x0500`).
    pub const UI_MASK: u32 = 1u32 << 5;
    /// Bitmask selecting `ANIMATION` (`0x0600`).
    pub const ANIMATION_MASK: u32 = 1u32 << 6;
    /// Bitmask selecting `AUDIO` (`0x0700`).
    pub const AUDIO_MASK: u32 = 1u32 << 7;
    /// Bitmask selecting `PARTICLES` (`0x0800`).
    pub const PARTICLES_MASK: u32 = 1u32 << 8;
    /// Bitmask selecting `VIDEO_NET` (`0x0900`).
    pub const VIDEO_NET_MASK: u32 = 1u32 << 9;
}

/// Lifecycle phase of an engine event.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EventPhase {
    /// Event or gesture started (discrete, never coalesced).
    Start = 0,
    /// Continuous per-frame state/value update (coalesced per `(source, event_id)`).
    Update = 1,
    /// Event or gesture completed cleanly (discrete, never coalesced).
    End = 2,
    /// Event or gesture aborted before completion (discrete, never coalesced).
    Cancel = 3,
}

impl EventPhase {
    /// Converts a raw ABI discriminant to [`EventPhase`].
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Start),
            1 => Some(Self::Update),
            2 => Some(Self::End),
            3 => Some(Self::Cancel),
            _ => None,
        }
    }

    /// Raw ABI discriminant.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Stable identifier of an engine event within its 256-ID domain block.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EventId(pub u16);

impl EventId {
    // ------------------------------------------------------------------
    // 0x0000..=0x00FF: Core / App lifecycle
    // ------------------------------------------------------------------
    pub const APP_QUIT: Self = Self(EventBlock::CORE);
    pub const APP_FOCUS_GAINED: Self = Self(EventBlock::CORE + 1);
    pub const APP_FOCUS_LOST: Self = Self(EventBlock::CORE + 2);
    pub const APP_SUSPENDED: Self = Self(EventBlock::CORE + 3);
    pub const APP_RESUMED: Self = Self(EventBlock::CORE + 4);
    pub const APP_LOW_MEMORY: Self = Self(EventBlock::CORE + 5);
    /// The monitors the platform reports changed; `u64_aux` carries the
    /// generation of the new list.
    pub const MONITORS_CHANGED: Self = Self(EventBlock::CORE + 6);

    // ------------------------------------------------------------------
    // 0x0100..=0x01FF: Input
    // ------------------------------------------------------------------
    pub const INPUT_ACTION: Self = Self(EventBlock::INPUT);
    pub const INPUT_DEVICE_CONNECTED: Self = Self(EventBlock::INPUT + 1);
    pub const INPUT_DEVICE_DISCONNECTED: Self = Self(EventBlock::INPUT + 2);
    pub const INPUT_UNPAIRED_DEVICE_USE: Self = Self(EventBlock::INPUT + 3);
    pub const INPUT_SCHEME_CHANGED: Self = Self(EventBlock::INPUT + 4);
    pub const INPUT_REBIND: Self = Self(EventBlock::INPUT + 5);
    pub const INPUT_ACTION_ACTUATED: Self = Self(EventBlock::INPUT + 6);

    // ------------------------------------------------------------------
    // 0x0200..=0x02FF: Physics 2D
    // ------------------------------------------------------------------
    pub const PHYSICS2D_COLLISION: Self = Self(EventBlock::PHYSICS2D);
    pub const PHYSICS2D_TRIGGER: Self = Self(EventBlock::PHYSICS2D + 1);
    pub const PHYSICS2D_JOINT_BROKEN: Self = Self(EventBlock::PHYSICS2D + 2);

    // ------------------------------------------------------------------
    // 0x0300..=0x03FF: Physics 3D
    // ------------------------------------------------------------------
    pub const PHYSICS3D_COLLISION: Self = Self(EventBlock::PHYSICS3D);
    pub const PHYSICS3D_TRIGGER: Self = Self(EventBlock::PHYSICS3D + 1);
    pub const PHYSICS3D_JOINT_BROKEN: Self = Self(EventBlock::PHYSICS3D + 2);

    // ------------------------------------------------------------------
    // 0x0400..=0x04FF: Tween
    // ------------------------------------------------------------------
    pub const TWEEN_COMPLETED: Self = Self(EventBlock::TWEEN);
    pub const TWEEN_TERMINATED: Self = Self(EventBlock::TWEEN + 1);
    pub const TWEEN_CALLBACK: Self = Self(EventBlock::TWEEN + 2);
    pub const TWEEN_OUTPUT: Self = Self(EventBlock::TWEEN + 3);
    pub const TWEEN_RELEASE: Self = Self(EventBlock::TWEEN + 4);
    pub const TWEEN_OBSERVER: Self = Self(EventBlock::TWEEN + 5);

    // ------------------------------------------------------------------
    // 0x0500..=0x05FF: UI (IDs preserved at 0x0500 + id)
    // ------------------------------------------------------------------
    pub const UI_HOVER: Self = Self(EventBlock::UI + 1);
    pub const UI_PRESS: Self = Self(EventBlock::UI + 2);
    pub const UI_CLICK: Self = Self(EventBlock::UI + 3);
    pub const UI_SCROLL: Self = Self(EventBlock::UI + 4);
    pub const UI_FOCUS: Self = Self(EventBlock::UI + 7);
    pub const UI_CHANGE: Self = Self(EventBlock::UI + 8);
    pub const UI_COMMAND: Self = Self(EventBlock::UI + 9);
    pub const UI_SUBMIT: Self = Self(EventBlock::UI + 10);
    pub const UI_DRAG: Self = Self(EventBlock::UI + 11);
    pub const UI_DRAG_OVER: Self = Self(EventBlock::UI + 12);
    pub const UI_POPUP: Self = Self(EventBlock::UI + 13);
    /// UI Key event (`0x0500 + 14`).
    pub const UI_KEY: Self = Self(EventBlock::UI + 14);
    pub const UI_TRANSITION: Self = Self(EventBlock::UI + 15);
    pub const UI_ANIMATION: Self = Self(EventBlock::UI + 16);
    /// Reserved UI Load event (`0x0500 + 18`).
    pub const UI_LOAD: Self = Self(EventBlock::UI + 18);
    pub const UI_INPUT: Self = Self(EventBlock::UI + 19);
    pub const UI_DOUBLE_CLICK: Self = Self(EventBlock::UI + 20);
    pub const UI_CONTEXT_MENU: Self = Self(EventBlock::UI + 21);
    pub const UI_WHEEL: Self = Self(EventBlock::UI + 22);
    pub const UI_FOCUS_IN: Self = Self(EventBlock::UI + 23);
    pub const UI_FOCUS_OUT: Self = Self(EventBlock::UI + 24);
    pub const UI_RESET: Self = Self(EventBlock::UI + 25);

    // ------------------------------------------------------------------
    // 0x0600..=0x06FF: Animation & Timeline
    // ------------------------------------------------------------------
    pub const ANIMATION_TAG: Self = Self(EventBlock::ANIMATION);
    pub const SPRITE_ANIMATOR_FINISHED: Self = Self(EventBlock::ANIMATION + 1);
    pub const TIMELINE_MARKER: Self = Self(EventBlock::ANIMATION + 2);
    pub const TIMELINE_FINISHED: Self = Self(EventBlock::ANIMATION + 3);

    // ------------------------------------------------------------------
    // 0x0700..=0x07FF: Audio
    // ------------------------------------------------------------------
    pub const AUDIO_MARKER: Self = Self(EventBlock::AUDIO);
    pub const AUDIO_BEAT: Self = Self(EventBlock::AUDIO + 1);
    pub const AUDIO_BAR: Self = Self(EventBlock::AUDIO + 2);
    pub const AUDIO_SUBDIVISION: Self = Self(EventBlock::AUDIO + 3);
    pub const AUDIO_PROGRAMMER_REQUEST: Self = Self(EventBlock::AUDIO + 4);
    pub const AUDIO_EVENT_STOPPED: Self = Self(EventBlock::AUDIO + 5);
    pub const AUDIO_DEVICE_LIST_CHANGED: Self = Self(EventBlock::AUDIO + 6);
    pub const AUDIO_INPUT_DEVICE_LOST: Self = Self(EventBlock::AUDIO + 7);
    pub const AUDIO_INPUT_PERMISSION: Self = Self(EventBlock::AUDIO + 8);
    pub const AUDIO_OUTPUT_DEVICE_CHANGED: Self = Self(EventBlock::AUDIO + 9);
    pub const AUDIO_OUTPUT_DEVICE_FAILED: Self = Self(EventBlock::AUDIO + 10);
    pub const AUDIO_SESSION_STATE_CHANGED: Self = Self(EventBlock::AUDIO + 11);
    pub const AUDIO_CONCURRENCY_DECISION: Self = Self(EventBlock::AUDIO + 12);

    // ------------------------------------------------------------------
    // 0x0800..=0x08FF: Particles 2D & 3D
    // ------------------------------------------------------------------
    pub const PARTICLE_DEATH_2D: Self = Self(EventBlock::PARTICLES);
    pub const PARTICLE_COLLISION_2D: Self = Self(EventBlock::PARTICLES + 1);
    pub const PARTICLE_FINISHED_2D: Self = Self(EventBlock::PARTICLES + 2);
    pub const PARTICLE_DEATH_3D: Self = Self(EventBlock::PARTICLES + 3);
    pub const PARTICLE_COLLISION_3D: Self = Self(EventBlock::PARTICLES + 4);
    pub const PARTICLE_FINISHED_3D: Self = Self(EventBlock::PARTICLES + 5);

    // ------------------------------------------------------------------
    // 0x0900..=0x09FF: Video & Net
    // ------------------------------------------------------------------
    pub const VIDEO_SOURCE_LOADING: Self = Self(EventBlock::VIDEO_NET);
    pub const VIDEO_SOURCE_REPLACED: Self = Self(EventBlock::VIDEO_NET + 1);
    pub const VIDEO_READY: Self = Self(EventBlock::VIDEO_NET + 2);
    pub const VIDEO_STARTED: Self = Self(EventBlock::VIDEO_NET + 3);
    pub const VIDEO_PAUSED: Self = Self(EventBlock::VIDEO_NET + 4);
    pub const VIDEO_STOPPED: Self = Self(EventBlock::VIDEO_NET + 5);
    pub const VIDEO_SEEK_COMPLETED: Self = Self(EventBlock::VIDEO_NET + 6);
    pub const VIDEO_ENDED: Self = Self(EventBlock::VIDEO_NET + 7);
    pub const VIDEO_LOOPED: Self = Self(EventBlock::VIDEO_NET + 8);
    pub const VIDEO_STALLED: Self = Self(EventBlock::VIDEO_NET + 9);
    pub const VIDEO_ERROR: Self = Self(EventBlock::VIDEO_NET + 10);
    pub const NET_CONNECTED: Self = Self(EventBlock::VIDEO_NET + 16);
    pub const NET_DISCONNECTED: Self = Self(EventBlock::VIDEO_NET + 17);
    pub const NET_ERROR: Self = Self(EventBlock::VIDEO_NET + 18);

    /// Construct from a raw 16-bit identifier.
    pub const fn from_raw(raw: u16) -> Self {
        Self(raw)
    }

    /// Raw 16-bit identifier.
    pub const fn value(self) -> u16 {
        self.0
    }

    /// 0-based 256-ID domain block index.
    pub const fn block_index(self) -> usize {
        EventBlock::index(self)
    }

    /// Local offset within the event's 256-ID domain block.
    pub const fn block_offset(self) -> u8 {
        EventBlock::offset(self)
    }
}
