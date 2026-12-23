use crate::control_path::ActionId;
use crate::intent_log::IntentLog;
use crate::types::{ActionPhase, InputValue};

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// State machine that gates when an action transitions through phases.
/// Sits between binding resolution and the intent log.
pub trait Interaction: Send + Sync + 'static {
    /// Called each frame with the raw resolved value and elapsed time.
    /// Returns the phase transition to emit, or `None` to suppress.
    fn process(&mut self, value: InputValue, is_actuated: bool, time: f64, dt: f64) -> Option<ActionPhase>;

    /// Reset internal state (called when the action is disabled or context is popped).
    fn reset(&mut self);
}

// ---------------------------------------------------------------------------
// Descriptor (storable on Binding, used to create stateful instances)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PressMode {
    PressOnly,
    ReleaseOnly,
    PressAndRelease,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InteractionDescriptor {
    Hold {
        duration: f64,
    },
    Tap {
        duration: f64,
    },
    SlowTap {
        duration: f64,
    },
    MultiTap {
        tap_count: u32,
        tap_delay: f64,
    },
    Press {
        mode: PressMode,
    },
    Threshold {
        press: f32,
        release: f32,
    },
    /// Pressed only while the `chord` action is pressed too.
    Chorded {
        chord: ActionId,
    },
    /// Pressed once the `steps` actions performed in order, the first step
    /// at most `window` seconds before the next and the last at most
    /// `window` seconds before the press.
    Combo {
        window: f64,
        steps: Vec<ActionId>,
    },
    /// Performs on the press and again every `interval` seconds while held.
    Pulse {
        interval: f64,
    },
}

impl InteractionDescriptor {
    /// The actions the interaction reads: its chord or its combo's steps.
    /// An action whose binding reads others resolves after every action that
    /// reads none, so it sees their state of the same frame.
    pub fn named_actions(&self) -> &[ActionId] {
        match self {
            InteractionDescriptor::Chorded { chord } => std::slice::from_ref(chord),
            InteractionDescriptor::Combo { steps, .. } => steps,
            _ => &[],
        }
    }

    /// Whether the user's other actions let the binding of `action` press: a
    /// chord's action is pressed, or a combo already pressed or its steps
    /// performed in order before `time`.
    pub(crate) fn admits_press(&self, action: ActionId, intents: &IntentLog, time: f64) -> bool {
        match self {
            InteractionDescriptor::Chorded { chord } => intents.is_pressed(*chord),
            InteractionDescriptor::Combo { window, steps } => {
                intents.is_pressed(action) || intents.performed_in_order(steps, time, *window)
            }
            _ => true,
        }
    }

    /// Whether the action performs in the frame it starts.
    pub(crate) fn performs_on_start(&self) -> bool {
        matches!(
            self,
            InteractionDescriptor::Chorded { .. }
                | InteractionDescriptor::Combo { .. }
                | InteractionDescriptor::Pulse { .. }
        )
    }

    /// Whether `value` counts as a press, given whether the control was
    /// pressed before.
    pub(crate) fn is_pressed(&self, value: &InputValue, was_pressed: bool) -> bool {
        match self {
            InteractionDescriptor::Threshold { press, release } => {
                crosses_threshold(value, *press, *release, was_pressed)
            }
            _ => value.as_bool(),
        }
    }

    pub fn create(&self) -> Box<dyn Interaction> {
        match self {
            InteractionDescriptor::Hold { duration } => Box::new(HoldInteraction::new(*duration)),
            InteractionDescriptor::Tap { duration } => Box::new(TapInteraction::new(*duration)),
            InteractionDescriptor::SlowTap { duration } => Box::new(SlowTapInteraction::new(*duration)),
            InteractionDescriptor::MultiTap { tap_count, tap_delay } => {
                Box::new(MultiTapInteraction::new(*tap_count, *tap_delay))
            }
            InteractionDescriptor::Press { mode } => Box::new(PressInteraction::new(*mode)),
            InteractionDescriptor::Threshold { press, release } => {
                Box::new(ThresholdInteraction::new(*press, *release))
            }
            InteractionDescriptor::Chorded { .. } | InteractionDescriptor::Combo { .. } => {
                Box::new(GatedPressInteraction::default())
            }
            InteractionDescriptor::Pulse { interval } => Box::new(PulseInteraction::new(*interval)),
        }
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// Error returned when parsing an interaction descriptor string.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InteractionParseError {
    #[error("{interaction}: invalid {field}: {source}")]
    InvalidFloat {
        interaction: &'static str,
        field: String,
        #[source]
        source: std::num::ParseFloatError,
    },
    #[error("{interaction}: invalid {field}: {source}")]
    InvalidInt {
        interaction: &'static str,
        field: &'static str,
        #[source]
        source: std::num::ParseIntError,
    },
    #[error("MultiTap requires 2 arguments: tap_count, tap_delay")]
    InvalidMultiTapArgCount(usize),
    #[error("Press: unknown mode: {0}")]
    UnknownPressMode(String),
    #[error("Threshold requires named arguments: press=<value>, release=<value>")]
    UnnamedThresholdArgument,
    #[error("Threshold: unknown argument: {0}")]
    UnknownThresholdArgument(String),
    #[error("Threshold requires {0}")]
    MissingThresholdArgument(&'static str),
    #[error("Threshold press must be a finite number greater than zero")]
    InvalidThresholdPress,
    #[error("Threshold release must be a finite non-negative number")]
    InvalidThresholdRelease,
    #[error("Threshold release must be less than press")]
    ThresholdReleaseNotLessThanPress,
    #[error("Chorded requires the identity key of its chord action")]
    MissingChordAction,
    #[error("Combo requires a window and at least one step action, got {0} arguments")]
    InvalidComboArgCount(usize),
    #[error("Combo window must be a finite number greater than zero")]
    InvalidComboWindow,
    #[error("Combo step requires the identity key of an action")]
    MissingComboStep,
    #[error("Pulse interval must be a finite number greater than zero")]
    InvalidPulseInterval,
    #[error("unknown interaction: {0}")]
    UnknownInteraction(String),
}

pub fn parse_interaction(s: &str) -> Result<InteractionDescriptor, InteractionParseError> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("Hold(").and_then(|r| r.strip_suffix(')')) {
        let duration: f64 = inner
            .trim()
            .parse()
            .map_err(|source| InteractionParseError::InvalidFloat {
                interaction: "Hold",
                field: "duration".to_owned(),
                source,
            })?;
        return Ok(InteractionDescriptor::Hold { duration });
    }
    if let Some(inner) = s.strip_prefix("Tap(").and_then(|r| r.strip_suffix(')')) {
        let duration: f64 = inner
            .trim()
            .parse()
            .map_err(|source| InteractionParseError::InvalidFloat {
                interaction: "Tap",
                field: "duration".to_owned(),
                source,
            })?;
        return Ok(InteractionDescriptor::Tap { duration });
    }
    if let Some(inner) = s.strip_prefix("SlowTap(").and_then(|r| r.strip_suffix(')')) {
        let duration: f64 = inner
            .trim()
            .parse()
            .map_err(|source| InteractionParseError::InvalidFloat {
                interaction: "SlowTap",
                field: "duration".to_owned(),
                source,
            })?;
        return Ok(InteractionDescriptor::SlowTap { duration });
    }
    if let Some(inner) = s.strip_prefix("MultiTap(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 2 {
            return Err(InteractionParseError::InvalidMultiTapArgCount(parts.len()));
        }
        let tap_count: u32 = parts[0]
            .trim()
            .parse()
            .map_err(|source| InteractionParseError::InvalidInt {
                interaction: "MultiTap",
                field: "tap_count",
                source,
            })?;
        let tap_delay: f64 = parts[1]
            .trim()
            .parse()
            .map_err(|source| InteractionParseError::InvalidFloat {
                interaction: "MultiTap",
                field: "tap_delay".to_owned(),
                source,
            })?;
        return Ok(InteractionDescriptor::MultiTap { tap_count, tap_delay });
    }
    if let Some(inner) = s.strip_prefix("Press(").and_then(|r| r.strip_suffix(')')) {
        let mode = match inner.trim() {
            "PressOnly" => PressMode::PressOnly,
            "ReleaseOnly" => PressMode::ReleaseOnly,
            "PressAndRelease" => PressMode::PressAndRelease,
            other => return Err(InteractionParseError::UnknownPressMode(other.to_owned())),
        };
        return Ok(InteractionDescriptor::Press { mode });
    }
    if let Some(inner) = s.strip_prefix("Threshold(").and_then(|r| r.strip_suffix(')')) {
        let (press, release) = parse_threshold_args(inner)?;
        return Ok(InteractionDescriptor::Threshold { press, release });
    }
    if let Some(inner) = s.strip_prefix("Chorded(").and_then(|r| r.strip_suffix(')')) {
        let chord = inner.trim();
        if chord.is_empty() {
            return Err(InteractionParseError::MissingChordAction);
        }
        return Ok(InteractionDescriptor::Chorded {
            chord: ActionId::from_key(chord),
        });
    }
    if let Some(inner) = s.strip_prefix("Combo(").and_then(|r| r.strip_suffix(')')) {
        return parse_combo_args(inner);
    }
    if let Some(inner) = s.strip_prefix("Pulse(").and_then(|r| r.strip_suffix(')')) {
        let interval = parse_seconds("Pulse", "interval", inner)?;
        if !interval.is_finite() || interval <= 0.0 {
            return Err(InteractionParseError::InvalidPulseInterval);
        }
        return Ok(InteractionDescriptor::Pulse { interval });
    }
    Err(InteractionParseError::UnknownInteraction(s.to_owned()))
}

fn parse_seconds(interaction: &'static str, field: &str, text: &str) -> Result<f64, InteractionParseError> {
    text.trim()
        .parse()
        .map_err(|source| InteractionParseError::InvalidFloat {
            interaction,
            field: field.to_owned(),
            source,
        })
}

/// `Combo(<window>, <step>, ...)`: the window in seconds, then the identity
/// keys of the step actions in order.
fn parse_combo_args(inner: &str) -> Result<InteractionDescriptor, InteractionParseError> {
    let parts: Vec<&str> = inner.split(',').collect();
    if parts.len() < 2 {
        return Err(InteractionParseError::InvalidComboArgCount(parts.len()));
    }
    let window = parse_seconds("Combo", "window", parts[0])?;
    if !window.is_finite() || window <= 0.0 {
        return Err(InteractionParseError::InvalidComboWindow);
    }
    let steps = parts[1..]
        .iter()
        .map(|step| match step.trim() {
            "" => Err(InteractionParseError::MissingComboStep),
            key => Ok(ActionId::from_key(key)),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(InteractionDescriptor::Combo { window, steps })
}

fn parse_threshold_args(inner: &str) -> Result<(f32, f32), InteractionParseError> {
    let mut press = None;
    let mut release = None;

    for part in inner.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            return Err(InteractionParseError::UnnamedThresholdArgument);
        };
        let key = key.trim();
        let parsed: f32 = value
            .trim()
            .parse()
            .map_err(|source| InteractionParseError::InvalidFloat {
                interaction: "Threshold",
                field: format!("{key} value"),
                source,
            })?;
        match key {
            "press" => press = Some(parsed),
            "release" => release = Some(parsed),
            other => return Err(InteractionParseError::UnknownThresholdArgument(other.to_owned())),
        }
    }

    let press = press.ok_or(InteractionParseError::MissingThresholdArgument("press"))?;
    let release = release.ok_or(InteractionParseError::MissingThresholdArgument("release"))?;
    if !press.is_finite() || press <= 0.0 {
        return Err(InteractionParseError::InvalidThresholdPress);
    }
    if !release.is_finite() || release < 0.0 {
        return Err(InteractionParseError::InvalidThresholdRelease);
    }
    if release >= press {
        return Err(InteractionParseError::ThresholdReleaseNotLessThanPress);
    }
    Ok((press, release))
}

// ---------------------------------------------------------------------------
// Hold
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum HoldState {
    Idle,
    Waiting(f64),
    Held,
}

#[derive(Debug)]
pub struct HoldInteraction {
    duration: f64,
    state: HoldState,
}

impl HoldInteraction {
    pub fn new(duration: f64) -> Self {
        Self {
            duration,
            state: HoldState::Idle,
        }
    }
}

impl Interaction for HoldInteraction {
    fn process(&mut self, _value: InputValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
        match self.state {
            HoldState::Idle => {
                if is_actuated {
                    self.state = HoldState::Waiting(time);
                    Some(ActionPhase::Started)
                } else {
                    None
                }
            }
            HoldState::Waiting(start) => {
                if !is_actuated {
                    self.state = HoldState::Idle;
                    Some(ActionPhase::Canceled)
                } else if time - start >= self.duration {
                    self.state = HoldState::Held;
                    Some(ActionPhase::Performed)
                } else {
                    None
                }
            }
            HoldState::Held => {
                if !is_actuated {
                    self.state = HoldState::Idle;
                    Some(ActionPhase::Canceled)
                } else {
                    None
                }
            }
        }
    }

    fn reset(&mut self) {
        self.state = HoldState::Idle;
    }
}

// ---------------------------------------------------------------------------
// Tap
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum TapState {
    Idle,
    Waiting(f64),
}

#[derive(Debug)]
pub struct TapInteraction {
    duration: f64,
    state: TapState,
}

impl TapInteraction {
    pub fn new(duration: f64) -> Self {
        Self {
            duration,
            state: TapState::Idle,
        }
    }
}

impl Interaction for TapInteraction {
    fn process(&mut self, _value: InputValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
        match self.state {
            TapState::Idle => {
                if is_actuated {
                    self.state = TapState::Waiting(time);
                    Some(ActionPhase::Started)
                } else {
                    None
                }
            }
            TapState::Waiting(start) => {
                let elapsed = time - start;
                if !is_actuated {
                    self.state = TapState::Idle;
                    if elapsed < self.duration {
                        Some(ActionPhase::Performed)
                    } else {
                        Some(ActionPhase::Canceled)
                    }
                } else if elapsed >= self.duration {
                    self.state = TapState::Idle;
                    Some(ActionPhase::Canceled)
                } else {
                    None
                }
            }
        }
    }

    fn reset(&mut self) {
        self.state = TapState::Idle;
    }
}

// ---------------------------------------------------------------------------
// SlowTap
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum SlowTapState {
    Idle,
    Waiting(f64),
}

#[derive(Debug)]
pub struct SlowTapInteraction {
    duration: f64,
    state: SlowTapState,
}

impl SlowTapInteraction {
    pub fn new(duration: f64) -> Self {
        Self {
            duration,
            state: SlowTapState::Idle,
        }
    }
}

impl Interaction for SlowTapInteraction {
    fn process(&mut self, _value: InputValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
        match self.state {
            SlowTapState::Idle => {
                if is_actuated {
                    self.state = SlowTapState::Waiting(time);
                    Some(ActionPhase::Started)
                } else {
                    None
                }
            }
            SlowTapState::Waiting(start) => {
                if !is_actuated {
                    self.state = SlowTapState::Idle;
                    if time - start >= self.duration {
                        Some(ActionPhase::Performed)
                    } else {
                        Some(ActionPhase::Canceled)
                    }
                } else {
                    None
                }
            }
        }
    }

    fn reset(&mut self) {
        self.state = SlowTapState::Idle;
    }
}

// ---------------------------------------------------------------------------
// MultiTap
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum MultiTapState {
    Idle,
    TapStart { start: f64, count: u32 },
    TapGap { gap_start: f64, count: u32 },
}

#[derive(Debug)]
pub struct MultiTapInteraction {
    tap_count: u32,
    tap_delay: f64,
    state: MultiTapState,
    last_count: u32,
}

impl MultiTapInteraction {
    pub fn new(tap_count: u32, tap_delay: f64) -> Self {
        Self {
            tap_count,
            tap_delay,
            state: MultiTapState::Idle,
            last_count: 0,
        }
    }

    /// Number of taps completed in the active or most recently finished streak.
    pub fn current_count(&self) -> u32 {
        match self.state {
            MultiTapState::Idle => self.last_count,
            MultiTapState::TapStart { count, .. } | MultiTapState::TapGap { count, .. } => count,
        }
    }
}

impl Interaction for MultiTapInteraction {
    fn process(&mut self, _value: InputValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
        match self.state {
            MultiTapState::Idle => {
                if is_actuated {
                    self.last_count = 1;
                    self.state = MultiTapState::TapStart { start: time, count: 1 };
                    Some(ActionPhase::Started)
                } else {
                    self.last_count = 0;
                    None
                }
            }
            MultiTapState::TapStart { start, count } => {
                let tap_elapsed = time - start;
                if !is_actuated && tap_elapsed < self.tap_delay {
                    // Released within time — enter gap
                    if count >= self.tap_count {
                        self.last_count = count;
                        self.state = MultiTapState::Idle;
                        Some(ActionPhase::Performed)
                    } else {
                        self.last_count = count;
                        self.state = MultiTapState::TapGap { gap_start: time, count };
                        None
                    }
                } else if tap_elapsed >= self.tap_delay {
                    // Held too long
                    self.last_count = 0;
                    self.state = MultiTapState::Idle;
                    Some(ActionPhase::Canceled)
                } else {
                    None
                }
            }
            MultiTapState::TapGap { gap_start, count } => {
                let gap_elapsed = time - gap_start;
                if is_actuated && gap_elapsed < self.tap_delay {
                    let new_count = count + 1;
                    self.last_count = new_count;
                    if new_count >= self.tap_count {
                        self.state = MultiTapState::Idle;
                        Some(ActionPhase::Performed)
                    } else {
                        self.state = MultiTapState::TapStart {
                            start: time,
                            count: new_count,
                        };
                        None
                    }
                } else if gap_elapsed >= self.tap_delay {
                    self.last_count = 0;
                    self.state = MultiTapState::Idle;
                    Some(ActionPhase::Canceled)
                } else {
                    None
                }
            }
        }
    }

    fn reset(&mut self) {
        self.state = MultiTapState::Idle;
        self.last_count = 0;
    }
}

// ---------------------------------------------------------------------------
// Press
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum PressState {
    Idle,
    Started,
    Active,
}

#[derive(Debug)]
pub struct PressInteraction {
    mode: PressMode,
    state: PressState,
}

impl PressInteraction {
    pub fn new(mode: PressMode) -> Self {
        Self {
            mode,
            state: PressState::Idle,
        }
    }
}

impl Interaction for PressInteraction {
    fn process(&mut self, _value: InputValue, is_actuated: bool, _time: f64, _dt: f64) -> Option<ActionPhase> {
        match (self.state, self.mode) {
            // -- PressOnly --
            (PressState::Idle, PressMode::PressOnly) => {
                if is_actuated {
                    self.state = PressState::Started;
                    Some(ActionPhase::Started)
                } else {
                    None
                }
            }
            (PressState::Started, PressMode::PressOnly) => {
                self.state = PressState::Active;
                Some(ActionPhase::Performed)
            }
            (PressState::Active, PressMode::PressOnly) => {
                if !is_actuated {
                    self.state = PressState::Idle;
                }
                None
            }

            // -- ReleaseOnly --
            (PressState::Idle, PressMode::ReleaseOnly) => {
                if is_actuated {
                    self.state = PressState::Active;
                    Some(ActionPhase::Started)
                } else {
                    None
                }
            }
            (PressState::Active, PressMode::ReleaseOnly) => {
                if !is_actuated {
                    self.state = PressState::Idle;
                    Some(ActionPhase::Performed)
                } else {
                    None
                }
            }

            // -- PressAndRelease --
            (PressState::Idle, PressMode::PressAndRelease) => {
                if is_actuated {
                    self.state = PressState::Started;
                    Some(ActionPhase::Started)
                } else {
                    None
                }
            }
            (PressState::Started, PressMode::PressAndRelease) => {
                self.state = PressState::Active;
                Some(ActionPhase::Performed)
            }
            (PressState::Active, PressMode::PressAndRelease) => {
                if !is_actuated {
                    self.state = PressState::Idle;
                    Some(ActionPhase::Performed)
                } else {
                    None
                }
            }

            // Started state is only used by PressOnly and PressAndRelease.
            // ReleaseOnly goes directly Idle -> Active.
            (PressState::Started, PressMode::ReleaseOnly) => {
                self.state = PressState::Active;
                None
            }
        }
    }

    fn reset(&mut self) {
        self.state = PressState::Idle;
    }
}

// ---------------------------------------------------------------------------
// Threshold
// ---------------------------------------------------------------------------

fn crosses_threshold(value: &InputValue, press: f32, release: f32, active: bool) -> bool {
    let amount = value.as_f32().abs();
    if active { amount > release } else { amount >= press }
}

#[derive(Debug)]
pub struct ThresholdInteraction {
    press: f32,
    release: f32,
    active: bool,
}

impl ThresholdInteraction {
    pub fn new(press: f32, release: f32) -> Self {
        Self {
            press,
            release,
            active: false,
        }
    }
}

impl Interaction for ThresholdInteraction {
    fn process(&mut self, value: InputValue, _is_actuated: bool, _time: f64, _dt: f64) -> Option<ActionPhase> {
        let next_active = crosses_threshold(&value, self.press, self.release, self.active);

        let phase = match (self.active, next_active) {
            (false, true) => ActionPhase::Started,
            (true, true) => ActionPhase::Performed,
            (true, false) => ActionPhase::Canceled,
            (false, false) => return None,
        };

        self.active = next_active;
        Some(phase)
    }

    fn reset(&mut self) {
        self.active = false;
    }
}

// ---------------------------------------------------------------------------
// Chorded and Combo
// ---------------------------------------------------------------------------

/// Starts on the press and cancels on the release. Chorded and Combo admit
/// the press through [`InteractionDescriptor::admits_press`] before it.
#[derive(Debug, Default)]
struct GatedPressInteraction {
    active: bool,
}

impl Interaction for GatedPressInteraction {
    fn process(&mut self, _value: InputValue, is_actuated: bool, _time: f64, _dt: f64) -> Option<ActionPhase> {
        match (self.active, is_actuated) {
            (false, true) => {
                self.active = true;
                Some(ActionPhase::Started)
            }
            (true, false) => {
                self.active = false;
                Some(ActionPhase::Canceled)
            }
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.active = false;
    }
}

// ---------------------------------------------------------------------------
// Pulse
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct PulseInteraction {
    interval: f64,
    /// When the next pulse is due while held.
    next: Option<f64>,
}

impl PulseInteraction {
    fn new(interval: f64) -> Self {
        Self { interval, next: None }
    }
}

impl Interaction for PulseInteraction {
    fn process(&mut self, _value: InputValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
        match (self.next, is_actuated) {
            (None, true) => {
                self.next = Some(time + self.interval);
                Some(ActionPhase::Started)
            }
            (Some(_), false) => {
                self.next = None;
                Some(ActionPhase::Canceled)
            }
            (Some(next), true) if time >= next => {
                // Keep the cadence; a frame longer than the interval skips
                // the pulses it missed instead of bursting them.
                let following = next + self.interval;
                self.next = Some(if following > time {
                    following
                } else {
                    time + self.interval
                });
                Some(ActionPhase::Performed)
            }
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.next = None;
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
#[path = "tests/interaction/mod.rs"]
mod tests;
