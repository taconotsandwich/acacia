//! Window-neutral snapshot of raw per-window input frames consumed by `acacia-input`.

use acacia_ecs::Resource;

/// EarlyUpdate schedule set where window backends feed raw input frames.
pub const WINDOW_INPUT_FEED_SET: &str = "ui_window_input_feed";

/// Logical pixels scrolled per line-based wheel report, matching `acacia-window`.
pub const WHEEL_LINE_PIXELS: f32 = 60.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeedPointerKind {
    #[default]
    Mouse,
    Touch,
    Pen,
    Ray,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FeedPointerButton {
    #[default]
    None,
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Other,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct FeedPointerRay {
    pub origin: [f32; 3],
    pub direction: [f32; 3],
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct FeedPointerSample {
    pub position: [f32; 2],
    pub buttons_mask: u8,
    pub pressure: f32,
    pub outside: bool,
    pub ray: Option<FeedPointerRay>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedPointerTransition {
    pub sequence: usize,
    pub button: FeedPointerButton,
    pub pressed: bool,
    /// The press ended without the pointer letting go.
    pub canceled: bool,
    pub sample: FeedPointerSample,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedWheelUnit {
    Lines,
    Pixels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedWheelPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedWheel {
    pub unit: FeedWheelUnit,
    pub phase: FeedWheelPhase,
    pub delta: [f32; 2],
}

impl FeedWheel {
    pub fn travel(&self, scale_factor: f32) -> [f32; 2] {
        self.delta.map(|delta| match self.unit {
            FeedWheelUnit::Lines => delta * WHEEL_LINE_PIXELS,
            FeedWheelUnit::Pixels => delta / scale_factor.max(0.0001),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FeedPointer {
    pub id: u64,
    pub kind: FeedPointerKind,
    pub frame_start: FeedPointerSample,
    pub transitions: Vec<FeedPointerTransition>,
    pub sample: FeedPointerSample,
    pub wheels: Vec<FeedWheel>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FeedKeyModifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedKeyPress {
    pub control_path: String,
    pub modifiers: FeedKeyModifiers,
    pub text_before: usize,
    pub pointer_sequence: usize,
    pub key_sequence: usize,
    /// Whether the key was already held, so this press is an auto-repeat.
    pub repeat: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedKeyTransition {
    pub control_path: String,
    pub pressed: bool,
    pub modifiers: FeedKeyModifiers,
    pub pointer_sequence: usize,
    pub key_sequence: usize,
    pub focus_lost_cancel: bool,
    pub text_before: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedTextEvent {
    CompositionStarted,
    CompositionUpdated {
        text: String,
        selection: Option<(usize, usize)>,
    },
    Committed(String),
    /// Text produced by the associated key press.
    KeyText(String),
    CompositionEnded,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FeedComposition {
    pub active: bool,
    pub preedit: String,
    pub selection: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowFeedFrame {
    pub window: u64,
    pub scale_factor: f32,
    pub focused: bool,
    pub focus_lost: bool,
    pub keyboard_modifiers: FeedKeyModifiers,
    pub current_modifiers: FeedKeyModifiers,
    pub key_transitions: Vec<FeedKeyTransition>,
    pub key_presses: Vec<FeedKeyPress>,
    pub text_events: Vec<FeedTextEvent>,
    pub text_pointer_sequences: Vec<usize>,
    pub composition: FeedComposition,
    pub pointers: Vec<FeedPointer>,
}

/// The platform's double-click limits: the longest gap between two clicks,
/// and the farthest the pointer may drift from the first, that still make
/// one streak.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedDoubleClick {
    pub interval_secs: f64,
    /// In logical window pixels.
    pub slop_logical: f32,
}

impl Default for FeedDoubleClick {
    fn default() -> Self {
        Self {
            interval_secs: 0.5,
            slop_logical: 5.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WindowFramesFeed {
    pub windows: Vec<WindowFeedFrame>,
    pub macos_accelerators: bool,
    pub double_click: FeedDoubleClick,
}

#[allow(clippy::derivable_impls, reason = "macos_accelerators defaults to true on macOS")]
impl Default for WindowFramesFeed {
    fn default() -> Self {
        Self {
            windows: Vec::new(),
            macos_accelerators: cfg!(target_os = "macos"),
            double_click: FeedDoubleClick::default(),
        }
    }
}

impl Resource for WindowFramesFeed {}
