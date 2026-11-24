use super::*;

impl MixerEngine {
    fn delivery_voices(&self) -> impl Iterator<Item = &ActiveVoice> {
        self.active_voices
            .slots()
            .iter()
            .flatten()
            .chain(
                self.scheduled_voices
                    .slots()
                    .iter()
                    .flatten()
                    .map(|entry| &entry.voice),
            )
            .chain(
                self.transitions
                    .iter()
                    .flatten()
                    .flat_map(|group| group.voices.iter().flatten()),
            )
    }

    pub(super) fn prepare_delivery_command(
        &self,
        command: &crate::AudioCommand,
    ) -> Result<(), acacia_audio_core::AudioError> {
        let Some(delivery) = &self.delivery else {
            return Ok(());
        };
        // Commands run at one render boundary. Statuses for the same monitor
        // and sample coalesce. Include only monitors actually owned by this
        // command; unmonitored playback needs no status storage.
        let count = self
            .delivery_voices()
            .filter(|voice| voice.monitor.is_some())
            .count();
        delivery.prepare(count + command_monitors(command), 0)
    }
}

fn command_monitors(command: &crate::AudioCommand) -> usize {
    use crate::AudioCommand;
    match command {
        AudioCommand::Captured(captured) => captured.command.as_ref().map_or(0, command_monitors),
        AudioCommand::PlayGroup(group) => {
            group.commands.iter().flatten().map(command_monitors).sum()
        }
        AudioCommand::TransitionGroup(group) => group
            .voices
            .iter()
            .flatten()
            .filter(|voice| voice.monitor.is_some())
            .count(),
        AudioCommand::PlayVoice { start, .. }
        | AudioCommand::PlayStream { start, .. }
        | AudioCommand::PlayGranular { start, .. }
        | AudioCommand::PlayMidi { start, .. }
        | AudioCommand::PlaySourceGraph { start, .. }
        | AudioCommand::PlayOscillator { start, .. } => usize::from(start.monitor.is_some()),
        _ => 0,
    }
}

pub trait MixerDeliveryInternal: Sized {
    fn prepare_delivery_render(&self, frames: usize) -> Result<(), acacia_audio_core::AudioError>;
}

impl MixerDeliveryInternal for MixerEngine {
    fn prepare_delivery_render(&self, frames: usize) -> Result<(), acacia_audio_core::AudioError> {
        let Some(delivery) = &self.delivery else {
            return Ok(());
        };
        let mut publications = 0usize;
        let mut streams = 0usize;
        for voice in self.delivery_voices() {
            let spans = if voice.time_stretch.is_some() {
                // Each output frame crosses at most this many native source
                // intervals: bounded sample-rate conversion, playback rate and
                // tempo. Two endpoint intervals include fractional positions and
                // frame snapping. Every interval may have a different loop or
                // stream generation, so none may be silently discarded.
                (f64::from(self.render_limits.max_rate_ratio)
                    * f64::from(self.render_limits.max_playback_rate)
                    * acacia_audio_effects::time_pitch::MAX_RATE)
                    .ceil() as usize
                    + 2
            } else {
                1
            };
            if voice.monitor.is_some() {
                // Rendering may split at every output frame. Each split has one
                // coalesced state, with a final completion at the block end.
                publications =
                    publications.saturating_add(frames.saturating_mul(spans + 1).saturating_add(1));
            }
            if matches!(voice.sample_source, VoiceSampleSource::Stream(_))
                || voice.time_stretch_routes.iter().any(Option::is_some)
            {
                // Ordinary streaming can cross from its body to release in one
                // frame. Stretched spans already distinguish those two routes.
                streams = streams.saturating_add(frames.saturating_mul(spans.max(2)));
            }
        }
        delivery.prepare(publications, streams)
    }
}
