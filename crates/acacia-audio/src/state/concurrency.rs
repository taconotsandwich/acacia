use super::AudioState;
use crate::event::concurrency::{ConcurrencyPlayback, Member, MemberSource, PlannedStop};
use crate::event::ducking::DuckingState;
use crate::{AudioCommand, AudioError, ConcurrencyOptions, ConcurrencySettings, VoiceId};

pub(super) enum ConcurrencyControl {
    Stop(VoiceId),
    Volume(VoiceId, f32),
    Position(VoiceId, glam::Vec3),
    Listener(glam::Vec3),
}

impl ConcurrencyControl {
    pub fn from_command(command: &AudioCommand) -> Option<Self> {
        match command {
            AudioCommand::StopVoice { voice_id, .. } => Some(Self::Stop(*voice_id)),
            AudioCommand::SetVoiceVolume {
                voice_id, volume, ..
            } => Some(Self::Volume(*voice_id, *volume)),
            AudioCommand::SetVoicePosition { voice_id, position } => {
                Some(Self::Position(*voice_id, *position))
            }
            AudioCommand::SetVoiceSpatial { voice_id, spatial } => {
                Some(Self::Position(*voice_id, spatial.position))
            }
            AudioCommand::SetListener {
                index: 0,
                listener: Some(listener),
            } => Some(Self::Listener(listener.state.position)),
            _ => None,
        }
    }

    pub fn apply(self, audio: &AudioState) {
        let mut concurrency = audio.concurrency.lock();
        let listener = concurrency.listener;
        match self {
            Self::Stop(id) => {
                concurrency.members.remove(&ConcurrencyPlayback::Voice(id));
                concurrency
                    .forced_stops
                    .remove(&ConcurrencyPlayback::Voice(id));
            }
            Self::Volume(id, volume) => {
                if let Some(member) = concurrency.members.get_mut(&ConcurrencyPlayback::Voice(id)) {
                    member.volume = volume;
                }
            }
            Self::Position(id, position) => {
                if let Some(member) = concurrency.members.get_mut(&ConcurrencyPlayback::Voice(id)) {
                    member.position = Some(position);
                    member.distance = position.distance(listener);
                }
            }
            Self::Listener(position) => concurrency.update_listener(position),
        }
    }
}

impl AudioState {
    pub(super) fn send_concurrent_start(
        &mut self,
        voice: VoiceId,
        mut command: AudioCommand,
        options: &ConcurrencyOptions,
        retiring: Option<VoiceId>,
    ) -> Result<DuckingState, AudioError> {
        options.validate()?;
        if options.groups.is_empty() {
            self.try_send(command)
                .map_err(|_| AudioError::CommandQueueFull)?;
            if let Some(retiring) = retiring {
                let mut concurrency = self.concurrency.lock();
                concurrency
                    .members
                    .remove(&ConcurrencyPlayback::Voice(retiring));
                concurrency
                    .forced_stops
                    .remove(&ConcurrencyPlayback::Voice(retiring));
            }
            return Ok(DuckingState::default());
        }
        let shared = self.concurrency.clone();
        let mut concurrency = shared.lock();
        concurrency.prune_finished();
        let start = match &mut command {
            AudioCommand::PlayVoice { start, .. }
            | AudioCommand::PlayStream { start, .. }
            | AudioCommand::PlayOscillator { start, .. }
            | AudioCommand::PlayGranular { start, .. }
            | AudioCommand::PlaySourceGraph { start, .. } => start,
            _ => unreachable!("prepared voice start"),
        };
        let position = start.spatial.as_ref().map(|spatial| spatial.position);
        let incoming = Member {
            source: MemberSource::Voice(options.clone()),
            owner: options.owner,
            protected: options.protected,
            order: 0,
            priority: start.priority,
            volume: start.volume,
            distance: position.map_or(0.0, |position| position.distance(concurrency.listener)),
            position,
            monitor: start.monitor.clone(),
        };
        let sample = self.clock.current_samples();
        let rate = self.clock.sample_rate();
        let mut victims = std::collections::BTreeMap::new();
        if let Some(retiring) = retiring {
            victims.insert(
                ConcurrencyPlayback::Voice(retiring),
                PlannedStop {
                    fade: crate::Fade::NONE,
                    cause: None,
                },
            );
        }
        let id = ConcurrencyPlayback::Voice(voice);
        let victims = match concurrency.plan(&incoming, sample, rate, victims) {
            Ok(victims) => victims,
            Err(rejection) => {
                self.diagnostics.reject_voice();
                return Err(concurrency.reject(id, incoming.owner, rejection));
            }
        };
        let undo = concurrency.admit(id, incoming, &victims, sample, rate);
        let mut ducking = DuckingState::default();
        let groups = concurrency.ducking_gains().remove(&id).unwrap_or_default();
        ducking.update(groups, sample, rate);
        start.ducking = ducking.envelope.snapshot(sample, rate);
        if self.try_send(command).is_err() {
            concurrency.rollback(undo);
            return Err(AudioError::CommandQueueFull);
        }
        concurrency.commit(undo, &victims);
        concurrency.forced_stops.extend(
            victims
                .into_iter()
                .filter(|(id, _)| Some(*id) != retiring.map(ConcurrencyPlayback::Voice))
                .map(|(id, stop)| (id, stop.fade)),
        );
        Ok(ducking)
    }

    pub(super) fn refresh_voice_concurrency(&mut self) {
        let stops: Vec<_> = self
            .concurrency
            .lock()
            .forced_stops
            .iter()
            .filter_map(|(id, fade)| match id {
                ConcurrencyPlayback::Voice(id) => Some((*id, *fade)),
                ConcurrencyPlayback::Event(_) => None,
            })
            .collect();
        for (id, fade) in stops {
            if self
                .tracked_voices
                .get(&id)
                .is_none_or(|tracked| tracked.monitor.read().state.is_terminal())
            {
                self.concurrency
                    .lock()
                    .forced_stops
                    .remove(&ConcurrencyPlayback::Voice(id));
            } else if self.stop(id, fade).is_err() {
                break;
            }
        }
        let shared = self.concurrency.clone();
        let mut concurrency = shared.lock();
        concurrency.prune_finished();
        let sample = self.clock.current_samples();
        let rate = self.clock.sample_rate();
        for (id, groups) in concurrency.ducking_gains() {
            let ConcurrencyPlayback::Voice(id) = id else {
                continue;
            };
            let Some(tracked) = self.tracked_voices.get_mut(&id) else {
                continue;
            };
            tracked.ducking.update(groups, sample, rate);
            let ramp = tracked.ducking.envelope.snapshot(sample, rate);
            if ramp.target != tracked.ducking_sent && self.set_event_ducking(id, ramp).is_ok() {
                self.tracked_voices
                    .get_mut(&id)
                    .expect("tracked voice")
                    .ducking_sent = ramp.target;
            }
        }
    }

    pub fn configure_concurrency(
        &mut self,
        name: &str,
        settings: ConcurrencySettings,
    ) -> Result<(), AudioError> {
        self.concurrency.lock().configure(name, settings)
    }

    pub fn concurrency_settings(&self, name: &str) -> Option<ConcurrencySettings> {
        self.concurrency.lock().settings(name)
    }

    pub fn remove_concurrency(&mut self, name: &str) -> Result<(), AudioError> {
        self.concurrency.lock().remove(name)
    }
}
