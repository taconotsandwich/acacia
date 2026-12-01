use crate::types::{ActionPhase, ActionValue};

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// State machine that gates when an action transitions through phases.
/// Sits between binding resolution and the intent log.
pub trait Interaction: Send + Sync + 'static {
    /// Called each frame with the raw resolved value and elapsed time.
    /// Returns the phase transition to emit, or `None` to suppress.
    fn process(&mut self, value: ActionValue, is_actuated: bool, time: f64, dt: f64) -> Option<ActionPhase>;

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
    Hold { duration: f64 },
    Tap { duration: f64 },
    SlowTap { duration: f64 },
    MultiTap { tap_count: u32, tap_delay: f64 },
    Press { mode: PressMode },
    Threshold { press: f32, release: f32 },
}

impl InteractionDescriptor {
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
        }
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

pub fn parse_interaction(s: &str) -> Result<InteractionDescriptor, String> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("Hold(").and_then(|r| r.strip_suffix(')')) {
        let duration: f64 = inner
            .trim()
            .parse()
            .map_err(|e| format!("Hold: invalid duration: {e}"))?;
        return Ok(InteractionDescriptor::Hold { duration });
    }
    if let Some(inner) = s.strip_prefix("Tap(").and_then(|r| r.strip_suffix(')')) {
        let duration: f64 = inner
            .trim()
            .parse()
            .map_err(|e| format!("Tap: invalid duration: {e}"))?;
        return Ok(InteractionDescriptor::Tap { duration });
    }
    if let Some(inner) = s.strip_prefix("SlowTap(").and_then(|r| r.strip_suffix(')')) {
        let duration: f64 = inner
            .trim()
            .parse()
            .map_err(|e| format!("SlowTap: invalid duration: {e}"))?;
        return Ok(InteractionDescriptor::SlowTap { duration });
    }
    if let Some(inner) = s.strip_prefix("MultiTap(").and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 2 {
            return Err("MultiTap requires 2 arguments: tap_count, tap_delay".to_string());
        }
        let tap_count: u32 = parts[0]
            .trim()
            .parse()
            .map_err(|e| format!("MultiTap: invalid tap_count: {e}"))?;
        let tap_delay: f64 = parts[1]
            .trim()
            .parse()
            .map_err(|e| format!("MultiTap: invalid tap_delay: {e}"))?;
        return Ok(InteractionDescriptor::MultiTap { tap_count, tap_delay });
    }
    if let Some(inner) = s.strip_prefix("Press(").and_then(|r| r.strip_suffix(')')) {
        let mode = match inner.trim() {
            "PressOnly" => PressMode::PressOnly,
            "ReleaseOnly" => PressMode::ReleaseOnly,
            "PressAndRelease" => PressMode::PressAndRelease,
            other => return Err(format!("Press: unknown mode: {other}")),
        };
        return Ok(InteractionDescriptor::Press { mode });
    }
    if let Some(inner) = s.strip_prefix("Threshold(").and_then(|r| r.strip_suffix(')')) {
        let (press, release) = parse_threshold_args(inner)?;
        return Ok(InteractionDescriptor::Threshold { press, release });
    }
    Err(format!("unknown interaction: {s}"))
}

fn parse_threshold_args(inner: &str) -> Result<(f32, f32), String> {
    let mut press = None;
    let mut release = None;

    for part in inner.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            return Err("Threshold requires named arguments: press=<value>, release=<value>".to_string());
        };
        let parsed: f32 = value
            .trim()
            .parse()
            .map_err(|e| format!("Threshold: invalid {} value: {e}", key.trim()))?;
        match key.trim() {
            "press" => press = Some(parsed),
            "release" => release = Some(parsed),
            other => return Err(format!("Threshold: unknown argument: {other}")),
        }
    }

    let press = press.ok_or_else(|| "Threshold requires press".to_string())?;
    let release = release.ok_or_else(|| "Threshold requires release".to_string())?;
    if !press.is_finite() || press <= 0.0 {
        return Err("Threshold press must be a finite number greater than zero".to_string());
    }
    if !release.is_finite() || release < 0.0 {
        return Err("Threshold release must be a finite non-negative number".to_string());
    }
    if release >= press {
        return Err("Threshold release must be less than press".to_string());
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
    fn process(&mut self, _value: ActionValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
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
    fn process(&mut self, _value: ActionValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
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
    fn process(&mut self, _value: ActionValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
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
    fn process(&mut self, _value: ActionValue, is_actuated: bool, time: f64, _dt: f64) -> Option<ActionPhase> {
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
    fn process(&mut self, _value: ActionValue, is_actuated: bool, _time: f64, _dt: f64) -> Option<ActionPhase> {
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
    fn process(&mut self, value: ActionValue, _is_actuated: bool, _time: f64, _dt: f64) -> Option<ActionPhase> {
        let amount = value.as_f32().abs();
        let next_active = if self.active {
            amount > self.release
        } else {
            amount >= self.press
        };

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

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
#[path = "tests/interaction/mod.rs"]
mod tests;
