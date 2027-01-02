use super::{TestStep, context::CommandQueue};
use crate::{FailureKind, InputRecording, RecordedInput, TestCommand, TestFailure};

#[derive(Default)]
pub struct TestInput {
    commands: CommandQueue,
    frame: u64,
    window: u64,
    clock: Option<(f32, f32)>,
    recording: Option<RecordingSession>,
    replay: Option<ReplaySession>,
}

struct RecordingSession {
    start: u64,
    clock: (f32, f32),
    commands: Vec<RecordedInput>,
    clock_changed: bool,
}

struct ReplaySession {
    start: u64,
    last_frame: u64,
    recording: InputRecording,
    next: usize,
}

impl TestInput {
    pub(super) fn new(commands: CommandQueue) -> Self {
        Self {
            commands,
            ..Default::default()
        }
    }

    pub fn begin_record(&mut self) -> Result<(), TestFailure> {
        self.require_idle()?;
        let clock = self.require_clock()?;
        self.recording = Some(RecordingSession {
            start: self.frame,
            clock,
            commands: Vec::new(),
            clock_changed: false,
        });
        Ok(())
    }

    pub fn end_record(&mut self) -> Result<InputRecording, TestFailure> {
        let recording = self
            .recording
            .take()
            .ok_or_else(|| failure("no input recording is active"))?;
        let clock = self.require_clock()?;
        if recording.clock_changed || clock != recording.clock {
            return Err(failure("input recording clock changed during capture"));
        }
        let mut duration = self
            .frame
            .checked_sub(recording.start)
            .ok_or_else(|| failure("recording frame clock moved backwards"))?
            .max(1);
        if let Some(last) = recording.commands.last() {
            duration = duration.max(
                last.frame
                    .checked_add(1)
                    .ok_or_else(|| failure("recording duration overflow"))?,
            );
        }
        let recording = InputRecording {
            frame_delta: clock.0,
            fixed_delta: clock.1,
            duration_frames: duration,
            commands: recording.commands,
        };
        recording.validate().map_err(|error| failure(error.to_string()))?;
        Ok(recording)
    }

    /// Enqueues frame-zero input now; the normal driver delivers later offsets.
    /// The returned wait includes the final input's application frame.
    pub fn replay(&mut self, recording: &InputRecording) -> Result<TestStep, TestFailure> {
        self.require_idle()?;
        let clock = self.require_clock()?;
        recording
            .validate_clock(clock.0, clock.1)
            .map_err(|error| failure(error.to_string()))?;
        self.frame
            .checked_add(recording.duration_frames)
            .ok_or_else(|| failure("replay frame clock overflow"))?;
        self.replay = Some(ReplaySession {
            start: self.frame,
            last_frame: self.frame,
            recording: recording.clone(),
            next: 0,
        });
        self.pump()?;
        Ok(TestStep::WaitFrames(recording.duration_frames))
    }

    fn require_idle(&self) -> Result<(), TestFailure> {
        if self.recording.is_some() || self.replay.is_some() {
            return Err(failure("finish the active recording or replay before starting another"));
        }
        Ok(())
    }

    fn require_clock(&self) -> Result<(f32, f32), TestFailure> {
        let clock = self
            .clock
            .ok_or_else(|| failure("input recording requires a live frame/fixed engine clock"))?;
        crate::recording::validate_clock(clock.0, clock.1).map_err(|error| failure(error.to_string()))?;
        Ok(clock)
    }

    pub(super) fn sync_clock(&mut self, frame: u64, clock: Option<(f32, f32)>) {
        self.frame = frame;
        self.clock = clock;
        if let Some(recording) = &mut self.recording {
            recording.clock_changed |= clock != Some(recording.clock) || frame < recording.start;
        }
    }

    pub(super) fn pump(&mut self) -> Result<(), TestFailure> {
        if self.replay.is_none() {
            return Ok(());
        }
        let clock = self.require_clock()?;
        let replay = self.replay.as_mut().expect("replay checked");
        replay
            .recording
            .validate_clock(clock.0, clock.1)
            .map_err(|error| failure(error.to_string()))?;
        if self.frame < replay.last_frame || self.frame > replay.last_frame.saturating_add(1) {
            return Err(failure("input replay requires consecutive engine frames"));
        }
        replay.last_frame = self.frame;
        let offset = self
            .frame
            .checked_sub(replay.start)
            .ok_or_else(|| failure("replay frame clock moved backwards"))?;
        while let Some(entry) = replay.recording.commands.get(replay.next) {
            if entry.frame > offset {
                break;
            }
            if entry.frame < offset {
                return Err(failure("input replay requires consecutive engine frames"));
            }
            self.commands.push(entry.command.clone());
            replay.next += 1;
        }
        if offset >= replay.recording.duration_frames {
            self.replay = None;
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, canceled: bool) -> Result<(), TestFailure> {
        let unfinished = self.recording.take().is_some() || self.replay.is_some();
        self.replay = None;
        if unfinished && !canceled {
            return Err(failure("test completed with an unfinished input recording or replay"));
        }
        Ok(())
    }

    fn enqueue(&mut self, command: TestCommand) {
        if let Some(recording) = &mut self.recording {
            if let Some(frame) = self.frame.checked_sub(recording.start) {
                recording.commands.push(RecordedInput {
                    frame,
                    command: command.clone(),
                });
            } else {
                recording.clock_changed = true;
            }
        }
        self.commands.push(command);
    }

    /// Send the keys, text and pointer that follow to `window`.
    pub fn set_window(&mut self, window: acacia_core::WindowId) {
        self.window = window.value();
    }

    pub fn press(&mut self, key: impl Into<String>) {
        self.enqueue(TestCommand::Press {
            window: self.window,
            key: key.into(),
        });
    }
    pub fn release(&mut self, key: impl Into<String>) {
        self.enqueue(TestCommand::Release {
            window: self.window,
            key: key.into(),
        });
    }
    pub fn type_text(&mut self, text: impl Into<String>) {
        self.enqueue(TestCommand::TypeText {
            window: self.window,
            text: text.into(),
        });
    }
    pub fn move_pointer(&mut self, x: f32, y: f32) {
        self.enqueue(TestCommand::MovePointer {
            window: self.window,
            x,
            y,
        });
    }
    pub fn press_mouse(&mut self, button: impl Into<String>) {
        self.enqueue(TestCommand::PressMouse {
            window: self.window,
            button: button.into(),
        });
    }
    pub fn release_mouse(&mut self, button: impl Into<String>) {
        self.enqueue(TestCommand::ReleaseMouse {
            window: self.window,
            button: button.into(),
        });
    }
    pub fn scroll(&mut self, x: f32, y: f32) {
        self.enqueue(TestCommand::Scroll {
            window: self.window,
            x,
            y,
        });
    }
    pub fn set_gamepad_button(&mut self, device: u32, button: u32, pressed: bool) {
        self.enqueue(TestCommand::SetGamepadButton {
            device,
            button,
            pressed,
        });
    }
    pub fn set_gamepad_axis(&mut self, device: u32, axis: u32, value: f32) {
        self.enqueue(TestCommand::SetGamepadAxis { device, axis, value });
    }
    pub fn release_all(&mut self) {
        self.enqueue(TestCommand::ReleaseAll);
    }
}

fn failure(message: impl Into<String>) -> TestFailure {
    TestFailure::new(FailureKind::Script, message)
}
