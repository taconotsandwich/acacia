use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_io::output::{OutputError, RecoveredOutput};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

type Response = Receiver<Result<RecoveredOutput, OutputError>>;

pub(super) enum RecoveryEvent {
    Lost,
    Restored(RecoveredOutput),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Recovery {
    pending: Option<Response>,
    next_attempt: Option<Instant>,
    failures: u32,
    reported: bool,
}

impl Recovery {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    fn failure(&mut self, now: Instant, error: String) -> RecoveryEvent {
        self.pending = None;
        let millis = (250u64 << self.failures.min(5)).min(5_000);
        self.next_attempt = Some(now + Duration::from_millis(millis));
        self.failures = self.failures.saturating_add(1);
        self.reported = true;
        RecoveryEvent::Failed(error)
    }

    pub(super) fn poll(
        &mut self,
        now: Instant,
        failed: bool,
        begin: impl FnOnce() -> Result<Response, OutputError>,
    ) -> Option<RecoveryEvent> {
        if let Some(response) = &self.pending {
            return match response.try_recv() {
                Ok(Ok(output)) => {
                    self.reset();
                    Some(RecoveryEvent::Restored(output))
                }
                Ok(Err(error)) => Some(self.failure(now, error.to_string())),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(self.failure(now, "audio output owner stopped during recovery".into()))
                }
            };
        }
        if !failed {
            self.reset();
            return None;
        }
        if self.next_attempt.is_some_and(|next| now < next) {
            return None;
        }
        match begin() {
            Ok(response) => self.pending = Some(response),
            Err(error) => return Some(self.failure(now, error.to_string())),
        }
        if self.reported {
            None
        } else {
            self.reported = true;
            Some(RecoveryEvent::Lost)
        }
    }
}

pub(super) struct PollOutputRecovery;

impl acacia_ecs::Command for PollOutputRecovery {
    fn apply(self: Box<Self>, world: &mut acacia_ecs::World) {
        let Some((control, generation, config)) = world
            .get_resource::<acacia_audio_device::Audio>()
            .filter(|audio| audio.output_mode() != Some(acacia_audio_mixer::AudioOutputMode::Manual))
            .filter(|audio| {
                !acacia_audio_io::session::Session::for_clock(
                    &acacia_audio_device::AudioState::of(audio).clock_handle(),
                )
                .suspended()
            })
            .and_then(|audio| {
                let state = acacia_audio_device::AudioState::of(&audio);
                let (control, generation) = state.runtime_lifecycle()?;
                Some((control, generation, state.runtime_config().clone()))
            })
        else {
            return;
        };
        let event = if let Some(mut runtime) = world.get_resource_mut::<super::ApplicationAudioRuntime>() {
            let runtime = &mut *runtime;
            let Some(output) = &runtime.output else {
                return;
            };
            runtime
                .recovery
                .get_mut()
                .expect("audio recovery")
                .poll(Instant::now(), output.has_error(), || output.begin_recovery(&config))
        } else {
            super::process::poll_output_recovery(&control, generation, &config)
        };
        let Some(event) = event else {
            return;
        };
        apply_event(world, event);
    }
}

fn apply_event(world: &mut acacia_ecs::World, event: RecoveryEvent) {
    let Some(mut audio) = world.get_resource_mut::<acacia_audio_device::Audio>() else {
        return;
    };
    let state = acacia_audio_device::AudioState::of_mut(&mut audio);
    let error = match event {
        RecoveryEvent::Restored(output) => {
            state.set_output_device(output.device, output.format.backend);
            state.set_output_format(Some(output.format));
            state.set_output_error(None);
            world.send_event(acacia_audio_device::notices::AudioOutputDeviceChanged);
            return;
        }
        RecoveryEvent::Lost => "audio output stopped; attempting device recovery".to_owned(),
        RecoveryEvent::Failed(error) => format!("audio output recovery failed: {error}"),
    };
    state.set_output_format(None);
    if state.output_error() != Some(&error) {
        state.set_output_error(Some(error));
        world.send_event(acacia_audio_device::notices::AudioOutputDeviceFailed);
    }
}

#[cfg(test)]
#[path = "../tests/plugin/recovery.rs"]
pub(crate) mod tests;
