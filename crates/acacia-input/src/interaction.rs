use crate::types::{ActionPhase, ActionValue};

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// State machine that gates when an action transitions through phases.
/// Sits between binding resolution and the intent log.
pub trait Interaction: Send + Sync + 'static {
    /// Called each frame with the raw resolved value and elapsed time.
    /// Returns the phase transition to emit, or `None` to suppress.
    fn process(
        &mut self,
        value: ActionValue,
        is_actuated: bool,
        time: f64,
        dt: f64,
    ) -> Option<ActionPhase>;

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
            InteractionDescriptor::SlowTap { duration } => {
                Box::new(SlowTapInteraction::new(*duration))
            }
            InteractionDescriptor::MultiTap {
                tap_count,
                tap_delay,
            } => Box::new(MultiTapInteraction::new(*tap_count, *tap_delay)),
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
    if let Some(inner) = s
        .strip_prefix("MultiTap(")
        .and_then(|r| r.strip_suffix(')'))
    {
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
        return Ok(InteractionDescriptor::MultiTap {
            tap_count,
            tap_delay,
        });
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
    if let Some(inner) = s
        .strip_prefix("Threshold(")
        .and_then(|r| r.strip_suffix(')'))
    {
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
            return Err(
                "Threshold requires named arguments: press=<value>, release=<value>".to_string(),
            );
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
    fn process(
        &mut self,
        _value: ActionValue,
        is_actuated: bool,
        time: f64,
        _dt: f64,
    ) -> Option<ActionPhase> {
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
    fn process(
        &mut self,
        _value: ActionValue,
        is_actuated: bool,
        time: f64,
        _dt: f64,
    ) -> Option<ActionPhase> {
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
    fn process(
        &mut self,
        _value: ActionValue,
        is_actuated: bool,
        time: f64,
        _dt: f64,
    ) -> Option<ActionPhase> {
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
}

impl MultiTapInteraction {
    pub fn new(tap_count: u32, tap_delay: f64) -> Self {
        Self {
            tap_count,
            tap_delay,
            state: MultiTapState::Idle,
        }
    }
}

impl Interaction for MultiTapInteraction {
    fn process(
        &mut self,
        _value: ActionValue,
        is_actuated: bool,
        time: f64,
        _dt: f64,
    ) -> Option<ActionPhase> {
        match self.state {
            MultiTapState::Idle => {
                if is_actuated {
                    self.state = MultiTapState::TapStart {
                        start: time,
                        count: 1,
                    };
                    Some(ActionPhase::Started)
                } else {
                    None
                }
            }
            MultiTapState::TapStart { start, count } => {
                let tap_elapsed = time - start;
                if !is_actuated && tap_elapsed < self.tap_delay {
                    // Released within time — enter gap
                    if count >= self.tap_count {
                        self.state = MultiTapState::Idle;
                        Some(ActionPhase::Performed)
                    } else {
                        self.state = MultiTapState::TapGap {
                            gap_start: time,
                            count,
                        };
                        None
                    }
                } else if tap_elapsed >= self.tap_delay {
                    // Held too long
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
    fn process(
        &mut self,
        _value: ActionValue,
        is_actuated: bool,
        _time: f64,
        _dt: f64,
    ) -> Option<ActionPhase> {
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
    fn process(
        &mut self,
        value: ActionValue,
        _is_actuated: bool,
        _time: f64,
        _dt: f64,
    ) -> Option<ActionPhase> {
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
mod tests {
    use super::*;

    fn val_on() -> ActionValue {
        ActionValue::Bool(true)
    }
    fn val_off() -> ActionValue {
        ActionValue::Bool(false)
    }

    // -- Parser --

    #[test]
    fn parse_hold() {
        assert_eq!(
            parse_interaction("Hold(0.4)").unwrap(),
            InteractionDescriptor::Hold { duration: 0.4 }
        );
    }

    #[test]
    fn parse_tap() {
        assert_eq!(
            parse_interaction("Tap(0.2)").unwrap(),
            InteractionDescriptor::Tap { duration: 0.2 }
        );
    }

    #[test]
    fn parse_slow_tap() {
        assert_eq!(
            parse_interaction("SlowTap(0.5)").unwrap(),
            InteractionDescriptor::SlowTap { duration: 0.5 }
        );
    }

    #[test]
    fn parse_multi_tap() {
        assert_eq!(
            parse_interaction("MultiTap(2, 0.3)").unwrap(),
            InteractionDescriptor::MultiTap {
                tap_count: 2,
                tap_delay: 0.3
            }
        );
    }

    #[test]
    fn parse_press_modes() {
        assert_eq!(
            parse_interaction("Press(PressOnly)").unwrap(),
            InteractionDescriptor::Press {
                mode: PressMode::PressOnly
            }
        );
        assert_eq!(
            parse_interaction("Press(ReleaseOnly)").unwrap(),
            InteractionDescriptor::Press {
                mode: PressMode::ReleaseOnly
            }
        );
        assert_eq!(
            parse_interaction("Press(PressAndRelease)").unwrap(),
            InteractionDescriptor::Press {
                mode: PressMode::PressAndRelease
            }
        );
    }

    #[test]
    fn parse_threshold() {
        assert_eq!(
            parse_interaction("Threshold(press=0.5, release=0.45)").unwrap(),
            InteractionDescriptor::Threshold {
                press: 0.5,
                release: 0.45
            }
        );
        assert_eq!(
            parse_interaction("Threshold(release=0.2, press=0.4)").unwrap(),
            InteractionDescriptor::Threshold {
                press: 0.4,
                release: 0.2
            }
        );
    }

    #[test]
    fn parse_threshold_rejects_invalid_values() {
        assert!(parse_interaction("Threshold(press=0.5)").is_err());
        assert!(parse_interaction("Threshold(press=0.5, release=0.6)").is_err());
        assert!(parse_interaction("Threshold(press=0.5, release=0.5)").is_err());
        assert!(parse_interaction("Threshold(press=0.0, release=0.0)").is_err());
        assert!(parse_interaction("Threshold(0.5, 0.4)").is_err());
    }

    #[test]
    fn parse_unknown_returns_error() {
        assert!(parse_interaction("FooBar(1.0)").is_err());
    }

    // -- Hold --

    #[test]
    fn hold_started_then_performed_after_duration() {
        let mut hold = HoldInteraction::new(0.4);
        let dt = 1.0 / 60.0;

        // Frame 0: press — Started
        assert_eq!(
            hold.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );

        // Frames 1..23 (time < 0.4): no emission
        for i in 1..24 {
            let t = i as f64 * dt;
            assert_eq!(hold.process(val_on(), true, t, dt), None);
        }

        // Frame 24 (time = 0.4): Performed
        let t = 24.0 * dt;
        assert_eq!(
            hold.process(val_on(), true, t, dt),
            Some(ActionPhase::Performed)
        );
    }

    #[test]
    fn hold_canceled_on_early_release() {
        let mut hold = HoldInteraction::new(0.4);
        let dt = 1.0 / 60.0;

        assert_eq!(
            hold.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Release at frame 5 (time ~0.083, well before 0.4)
        assert_eq!(
            hold.process(val_off(), false, 5.0 * dt, dt),
            Some(ActionPhase::Canceled)
        );
    }

    #[test]
    fn hold_canceled_after_held_and_released() {
        let mut hold = HoldInteraction::new(0.1);
        let dt = 1.0 / 60.0;

        assert_eq!(
            hold.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Reach Performed
        assert_eq!(
            hold.process(val_on(), true, 0.1, dt),
            Some(ActionPhase::Performed)
        );
        // Now in Held state — still held
        assert_eq!(hold.process(val_on(), true, 0.2, dt), None);
        // Release
        assert_eq!(
            hold.process(val_off(), false, 0.3, dt),
            Some(ActionPhase::Canceled)
        );
    }

    // -- Tap --

    #[test]
    fn tap_performed_on_quick_release() {
        let mut tap = TapInteraction::new(0.2);
        let dt = 1.0 / 60.0;

        assert_eq!(
            tap.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Release at 0.1s (within 0.2s window)
        assert_eq!(
            tap.process(val_off(), false, 0.1, dt),
            Some(ActionPhase::Performed)
        );
    }

    #[test]
    fn tap_canceled_if_held_too_long() {
        let mut tap = TapInteraction::new(0.2);
        let dt = 1.0 / 60.0;

        assert_eq!(
            tap.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Still held at 0.2s — Canceled
        assert_eq!(
            tap.process(val_on(), true, 0.2, dt),
            Some(ActionPhase::Canceled)
        );
    }

    #[test]
    fn tap_canceled_on_late_release() {
        let mut tap = TapInteraction::new(0.2);
        let dt = 1.0 / 60.0;

        assert_eq!(
            tap.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Frames pass without exceeding threshold check
        assert_eq!(tap.process(val_on(), true, 0.1, dt), None);
        // Release at 0.25s (after 0.2s window)
        assert_eq!(
            tap.process(val_off(), false, 0.25, dt),
            Some(ActionPhase::Canceled)
        );
    }

    // -- SlowTap --

    #[test]
    fn slow_tap_performed_on_late_release() {
        let mut st = SlowTapInteraction::new(0.5);
        let dt = 1.0 / 60.0;

        assert_eq!(
            st.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        assert_eq!(st.process(val_on(), true, 0.3, dt), None);
        // Release at 0.6s (after 0.5s minimum)
        assert_eq!(
            st.process(val_off(), false, 0.6, dt),
            Some(ActionPhase::Performed)
        );
    }

    #[test]
    fn slow_tap_canceled_on_early_release() {
        let mut st = SlowTapInteraction::new(0.5);
        let dt = 1.0 / 60.0;

        assert_eq!(
            st.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Release at 0.3s (before 0.5s minimum)
        assert_eq!(
            st.process(val_off(), false, 0.3, dt),
            Some(ActionPhase::Canceled)
        );
    }

    // -- MultiTap --

    #[test]
    fn multi_tap_two_taps_performed() {
        let mut mt = MultiTapInteraction::new(2, 0.3);
        let dt = 1.0 / 60.0;

        // Tap 1: press
        assert_eq!(
            mt.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Tap 1: release
        assert_eq!(mt.process(val_off(), false, 0.05, dt), None);
        // Tap 2: press within gap delay — count reaches 2 -> Performed
        assert_eq!(
            mt.process(val_on(), true, 0.15, dt),
            Some(ActionPhase::Performed)
        );
    }

    #[test]
    fn multi_tap_timeout_in_gap_cancels() {
        let mut mt = MultiTapInteraction::new(2, 0.3);
        let dt = 1.0 / 60.0;

        // Tap 1
        assert_eq!(
            mt.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        assert_eq!(mt.process(val_off(), false, 0.05, dt), None);
        // Gap timeout at 0.4s (exceeds 0.3s tap_delay)
        assert_eq!(
            mt.process(val_off(), false, 0.4, dt),
            Some(ActionPhase::Canceled)
        );
    }

    #[test]
    fn multi_tap_held_too_long_cancels() {
        let mut mt = MultiTapInteraction::new(2, 0.3);
        let dt = 1.0 / 60.0;

        assert_eq!(
            mt.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Hold past tap_delay
        assert_eq!(
            mt.process(val_on(), true, 0.3, dt),
            Some(ActionPhase::Canceled)
        );
    }

    #[test]
    fn multi_tap_three_taps() {
        let mut mt = MultiTapInteraction::new(3, 0.3);
        let dt = 1.0 / 60.0;

        // Tap 1
        assert_eq!(
            mt.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        assert_eq!(mt.process(val_off(), false, 0.05, dt), None);
        // Tap 2
        assert_eq!(mt.process(val_on(), true, 0.15, dt), None);
        assert_eq!(mt.process(val_off(), false, 0.2, dt), None);
        // Tap 3 — reaches count
        assert_eq!(
            mt.process(val_on(), true, 0.3, dt),
            Some(ActionPhase::Performed)
        );
    }

    // -- Press --

    #[test]
    fn press_only_started_then_performed() {
        let mut p = PressInteraction::new(PressMode::PressOnly);
        let dt = 1.0 / 60.0;

        // Frame 1: press — Started
        assert_eq!(
            p.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Frame 2: still held — Performed (immediate follow-up)
        assert_eq!(
            p.process(val_on(), true, dt, dt),
            Some(ActionPhase::Performed)
        );
        // Frame 3: still held — nothing
        assert_eq!(p.process(val_on(), true, 2.0 * dt, dt), None);
        // Release: nothing (PressOnly)
        assert_eq!(p.process(val_off(), false, 0.2, dt), None);
        // Can fire again
        assert_eq!(
            p.process(val_on(), true, 0.3, dt),
            Some(ActionPhase::Started)
        );
        assert_eq!(
            p.process(val_on(), true, 0.3 + dt, dt),
            Some(ActionPhase::Performed)
        );
    }

    #[test]
    fn release_only_performed_on_release() {
        let mut p = PressInteraction::new(PressMode::ReleaseOnly);
        let dt = 1.0 / 60.0;

        // Press: Started
        assert_eq!(
            p.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Release: Performed
        assert_eq!(
            p.process(val_off(), false, 0.1, dt),
            Some(ActionPhase::Performed)
        );
    }

    #[test]
    fn press_and_release_started_then_performed_on_both() {
        let mut p = PressInteraction::new(PressMode::PressAndRelease);
        let dt = 1.0 / 60.0;

        // Press — Started first
        assert_eq!(
            p.process(val_on(), true, 0.0, dt),
            Some(ActionPhase::Started)
        );
        // Next frame — Performed
        assert_eq!(
            p.process(val_on(), true, dt, dt),
            Some(ActionPhase::Performed)
        );
        // Release — Performed again
        assert_eq!(
            p.process(val_off(), false, 0.1, dt),
            Some(ActionPhase::Performed)
        );
    }

    // -- Threshold --

    #[test]
    fn threshold_hysteresis_prevents_flicker_between_press_and_release() {
        let mut threshold = ThresholdInteraction::new(0.5, 0.45);
        let dt = 1.0 / 60.0;

        assert_eq!(
            threshold.process(ActionValue::Axis(0.49), true, 0.0, dt),
            None
        );
        assert_eq!(
            threshold.process(ActionValue::Axis(0.5), true, 0.016, dt),
            Some(ActionPhase::Started)
        );
        assert_eq!(
            threshold.process(ActionValue::Axis(0.48), true, 0.033, dt),
            Some(ActionPhase::Performed)
        );
        assert_eq!(
            threshold.process(ActionValue::Axis(0.46), true, 0.050, dt),
            Some(ActionPhase::Performed)
        );
        assert_eq!(
            threshold.process(ActionValue::Axis(0.45), true, 0.066, dt),
            Some(ActionPhase::Canceled)
        );
        assert_eq!(
            threshold.process(ActionValue::Axis(0.47), true, 0.083, dt),
            None
        );
    }

    #[test]
    fn threshold_uses_custom_actuation_amount() {
        let mut threshold = ThresholdInteraction::new(0.5, 0.45);
        let dt = 1.0 / 60.0;

        assert_eq!(
            threshold.process(
                ActionValue::custom_with_actuation(1, 2, false, 0.49, [1]),
                true,
                0.0,
                dt,
            ),
            None
        );
        assert_eq!(
            threshold.process(
                ActionValue::custom_with_actuation(1, 2, true, 0.5, [1]),
                true,
                0.016,
                dt,
            ),
            Some(ActionPhase::Started)
        );
        assert_eq!(
            threshold.process(
                ActionValue::custom_with_actuation(1, 2, false, 0.48, [1]),
                false,
                0.033,
                dt,
            ),
            Some(ActionPhase::Performed)
        );
    }

    // -- Descriptor factory --

    #[test]
    fn descriptor_create_hold() {
        let desc = InteractionDescriptor::Hold { duration: 0.5 };
        let mut interaction = desc.create();
        // Verify it behaves as a Hold
        assert_eq!(
            interaction.process(val_on(), true, 0.0, 0.016),
            Some(ActionPhase::Started)
        );
    }

    // -- Reset --

    #[test]
    fn reset_returns_to_idle() {
        let mut hold = HoldInteraction::new(0.4);
        hold.process(val_on(), true, 0.0, 0.016);
        hold.reset();
        // After reset, pressing again should give Started (back to Idle)
        assert_eq!(
            hold.process(val_on(), true, 1.0, 0.016),
            Some(ActionPhase::Started)
        );
    }
}
