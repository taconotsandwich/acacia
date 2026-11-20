use super::*;
use crate::voice::fade::FadeInternal;

impl MixerEngine {
    pub(super) fn apply_playback_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::KeyOffVoice { voice_id } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.key_off();
                }
            }
            AudioCommand::StopVoice { voice_id, fade } => {
                let sample = self.clock.current_samples();
                self.stop_voice(voice_id, fade, sample);
            }
            AudioCommand::StopVoiceAt { voice_id, at, fade } => {
                self.stop_voice_at(voice_id, at, fade);
            }
            AudioCommand::PauseVoice { voice_id } => {
                self.pause_transition_sources(voice_id, true);
                let sample = self.clock.current_samples();
                if let Some(voice) = self.voice_mut(&voice_id)
                    && voice.state != VoiceState::Stopping
                {
                    voice.state = VoiceState::Paused;
                    voice.report(PlaybackState::Paused, sample);
                }
            }
            AudioCommand::ResumeVoice { voice_id } => {
                self.pause_transition_sources(voice_id, false);
                let sample = self.clock.current_samples();
                let scheduled = self.scheduled_voices.get_mut(&voice_id).is_some()
                    || self
                        .transitions
                        .iter()
                        .flatten()
                        .any(|group| group.contains(voice_id));
                if let Some(voice) = self.voice_mut(&voice_id)
                    && voice.state == VoiceState::Paused
                {
                    voice.state = VoiceState::Playing;
                    voice.report(
                        if scheduled {
                            PlaybackState::Scheduled
                        } else {
                            PlaybackState::Playing
                        },
                        sample,
                    );
                }
            }
            AudioCommand::SetVoiceVolume {
                voice_id,
                volume,
                fade,
            } => {
                let output_sample_rate = self.output_sample_rate;
                if let Some(voice) = self.voice_mut(&voice_id) {
                    let volume = sanitize_volume(volume);
                    voice.volume = volume;
                    voice.volume_fade = FadeState::new_transition(
                        voice.volume_fade.current,
                        volume,
                        fade.duration_samples(output_sample_rate),
                        fade.shape,
                    );
                }
            }
            AudioCommand::SetVoicePlaybackRate {
                voice_id,
                playback_rate,
            } => {
                let max_playback_rate = self.render_limits.max_playback_rate;
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.playback_rate = clamp_playback_rate(playback_rate, max_playback_rate);
                }
            }
            AudioCommand::SeekVoice { voice_id, frame } => {
                self.queue_seek(voice_id, frame);
            }
            AudioCommand::SetVoiceLoop {
                voice_id,
                looping,
                loop_region,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.set_loop(looping, loop_region);
                }
            }
            AudioCommand::ReplaceStream {
                voice_id,
                stream,
                release,
                start_frame,
                looping,
                loop_region,
                offset_seconds,
            } => {
                self.queue_stream_replacement(voice_id, stream, release, |stream, release| {
                    playhead::StreamReplacement {
                        stream,
                        release,
                        start_frame,
                        looping,
                        loop_region,
                        offset_seconds,
                    }
                });
            }
            _ => unreachable!("playback commands are routed by apply_prepared_command"),
        }
    }
}
