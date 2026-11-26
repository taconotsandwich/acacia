use super::{MixerEngine, MixerEngineInternal};
use acacia_audio_spatial::{ListenerSet, PreparedReverbZonesInternal};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use std::sync::Arc;

use crate::config::AudioConfig;
use crate::mixer::reclaim::{Reclaim, ReclaimSender};

impl MixerEngineInternal for MixerEngine {
    fn apply_runtime_update(
        &mut self,
        receiver: &mut acacia_audio_clock::transport::RuntimeReceiver<
            crate::state::RuntimeAudioCommand,
        >,
        mut update: Box<crate::mixer::runtime_update::RuntimeUpdate>,
        generation: u64,
    ) {
        if update.generation == generation {
            let next = update
                .receiver
                .take()
                .expect("runtime update owns a receiver");
            update.receiver = Some(std::mem::replace(receiver, next));
            let graph = update.graph.take().expect("runtime update owns its graph");
            self.apply_command(crate::AudioCommand::SetBusGraph { graph })
                .expect("runtime update admission reserves two reclaims");
        }
        self.reclaimer.defer(Reclaim::RuntimeUpdate(update));
    }

    fn can_accept_command(&mut self) -> bool {
        self.reclaimer.prepare_command()
    }

    fn defer_publications(
        &mut self,
        queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue,
    ) {
        self.delivery = Some(queue);
    }

    fn new_realtime(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        reclaim_tx: ReclaimSender,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Self::build(config, diagnostics, reclaim_tx, None, memory)
    }

    #[allow(clippy::result_large_err)] // Return ownership without allocating on the callback.
    fn reclaim_command(
        &mut self,
        mut command: crate::AudioCommand,
    ) -> Result<(), crate::AudioCommand> {
        if !self.can_accept_command() || self.prepare_delivery_command(&command).is_err() {
            return Err(command);
        }
        if let Some(queue) = &self.delivery {
            command.route_delivery(queue.clone());
        }
        command.report_retired(
            acacia_audio_voice::voice::monitor::PlaybackState::Stopped,
            self.clock.current_samples(),
        );
        self.reclaimer.defer(Reclaim::Command(command));
        Ok(())
    }

    fn render_resources(
        &self,
    ) -> Result<crate::mixer::control::RenderResources, acacia_audio_core::AudioError> {
        Ok(crate::mixer::control::RenderResources {
            physical_voices: self.spatial_voices.len(),
            meters: crate::mixer::graph::prepared_meters::PreparedMeters::new(
                self.graph
                    .buses
                    .iter()
                    .map(|bus| Ok(Arc::clone(&bus.meter))),
                self.render_scratch.memory(),
            )?,
            limits: self.render_limits,
            mix_layout: Arc::clone(&self.mix_layout),
            sample_rate: self.output_sample_rate,
        })
    }

    fn reset_runtime_generation(&mut self) {
        self.reclaimer.retry_pending();
        let reclaimer = &mut self.reclaimer;
        let sample = self.clock.current_samples();
        self.active_voices.drain(|voice| {
            voice.report(
                acacia_audio_voice::voice::monitor::PlaybackState::Stopped,
                sample,
            );
            reclaimer.defer(Reclaim::Voice(voice));
        });
        self.scheduled_voices.drain(|scheduled| {
            scheduled.voice.report(
                acacia_audio_voice::voice::monitor::PlaybackState::Stopped,
                sample,
            );
            reclaimer.defer(Reclaim::Voice(scheduled.voice));
        });
        for slot in &mut self.transitions {
            if let Some(group) = slot.take() {
                group.report(
                    acacia_audio_voice::voice::monitor::PlaybackState::Stopped,
                    sample,
                );
                reclaimer.defer(Reclaim::Command(crate::AudioCommand::TransitionGroup(
                    group,
                )));
            }
        }
        if let Some(delivery) = &self.delivery {
            delivery.retire(sample);
        }
        if let Some(storage) = self.reflections.take() {
            reclaimer.defer(Reclaim::Command(crate::AudioCommand::Reflect(
                crate::command::ReflectCommand::Prepare { storage },
            )));
        }
        self.master_volume = 1.0;
        self.speed_of_sound = self.default_speed_of_sound;
        self.listeners = ListenerSet::default();
        self.reverb_zones.clear();
        self.clock.set_paused(false);
        self.graph.reset();
        if let Some(compensation) = &mut self.compensation {
            compensation.disable();
        }
        for spatial in &mut self.spatial_voices {
            spatial.reset();
        }
    }
}
