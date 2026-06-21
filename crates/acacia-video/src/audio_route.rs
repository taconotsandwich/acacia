//! Shared audio routing for video surfaces (feature `audio`).
//!
//! Both the UI `<Video>` element and the in-world `VideoPlayer` component route
//! a clip's PCM to the [`acacia_audio`] mixer and let the audio sample clock be
//! the A/V-sync master. The logic is identical across surfaces; only the mixer
//! voice id differs (a UI surface key vs. an entity-derived key), so it is
//! passed in explicitly.

use acacia_audio::{AudioClock, AudioState};

use crate::clip::VideoClip;
use crate::instance::{PlaybackState, VideoPlayback};

/// Route a video's PCM to the audio mixer following its transport state, and
/// return the A/V-sync master time in seconds (elapsed since this video's audio
/// started, read from the shared DSP clock). Returns `None` when there is no
/// audio track or engine, in which case playback falls back to the frame dt.
///
/// `voice_id` is the stable mixer voice id for this surface.
pub(crate) fn route_audio_and_master(
    pb: &mut VideoPlayback,
    clip: &VideoClip,
    voice_id: u32,
    audio_state: Option<&AudioState>,
    audio_clock: Option<&AudioClock>,
) -> Option<f64> {
    use acacia_audio::{AudioCommand, BusId, VoiceId, VoiceSource};

    let audio_state = audio_state?;
    let audio_clock = audio_clock?;
    let track = clip.audio.as_ref()?;
    let clock = &audio_clock.0;
    let now = clock.current_samples();
    let rate = clock.sample_rate().max(1);

    match pb.state {
        PlaybackState::Playing => {
            if pb.audio_voice.is_none() {
                // Start (or restart, e.g. after a seek) the audio voice at the
                // current playback position so audio and video share an origin.
                let start_seconds = pb.clock.max(0.0);
                let start_frame = (start_seconds * f64::from(track.sample_rate)) as u64;
                let voice = VoiceId(voice_id);
                let _ = audio_state.command_tx.send(AudioCommand::PlayVoice {
                    voice_id: voice,
                    source: VoiceSource::Buffer,
                    bus: BusId(0),
                    priority: 200,
                    clip_data: track.samples.clone(),
                    clip_sample_rate: track.sample_rate,
                    clip_channels: track.channels,
                    start_frame,
                    fade_in_samples: 0,
                    volume: 1.0,
                    pitch: 1.0,
                    pan: 0.0,
                    looping: pb.looping,
                    spatial: None,
                });
                pb.audio_voice = Some(voice.0);
                // Back-date the start sample so the derived master time equals
                // the current position (0 for a fresh start, the seek point on
                // a restart).
                pb.audio_start_samples =
                    Some(now.saturating_sub((start_seconds * f64::from(rate)) as u64));
                pb.audio_paused = false;
            } else if pb.audio_paused {
                if let Some(v) = pb.audio_voice {
                    let _ = audio_state.command_tx.send(AudioCommand::ResumeVoice {
                        voice_id: VoiceId(v),
                    });
                }
                pb.audio_paused = false;
            }
        }
        PlaybackState::Paused => {
            if pb.audio_voice.is_some() && !pb.audio_paused {
                if let Some(v) = pb.audio_voice {
                    let _ = audio_state.command_tx.send(AudioCommand::PauseVoice {
                        voice_id: VoiceId(v),
                    });
                }
                pb.audio_paused = true;
            }
        }
        PlaybackState::Stopped => {
            if let Some(v) = pb.audio_voice.take() {
                let _ = audio_state.command_tx.send(AudioCommand::StopVoice {
                    voice_id: VoiceId(v),
                    fade_ms: 0,
                });
            }
            pb.audio_start_samples = None;
            pb.audio_paused = false;
        }
    }

    pb.audio_start_samples
        .map(|start| now.saturating_sub(start) as f64 / f64::from(rate))
}

/// Stop and forget a playback's audio voice after a seek so it is restarted at
/// the new position by the next [`route_audio_and_master`] call.
pub(crate) fn reset_audio_after_seek(pb: &mut VideoPlayback, audio_state: Option<&AudioState>) {
    use acacia_audio::{AudioCommand, VoiceId};
    if let (Some(audio_state), Some(voice)) = (audio_state, pb.audio_voice.take()) {
        let _ = audio_state.command_tx.send(AudioCommand::StopVoice {
            voice_id: VoiceId(voice),
            fade_ms: 0,
        });
    }
    pb.audio_start_samples = None;
    pb.audio_paused = false;
}
