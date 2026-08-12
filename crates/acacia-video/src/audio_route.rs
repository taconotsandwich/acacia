//! Audio routing and sample-clock synchronization for UI video playback.

use acacia_audio::{AudioClock, AudioState};

use crate::clip::VideoClip;
use crate::instance::{PlaybackState, VideoPlayback};

pub(crate) fn route_audio_and_master(
    playback: &mut VideoPlayback,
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
    let output_rate = clock.sample_rate().max(1);
    let speed = finite_nonnegative(playback.speed);

    if playback.audio_voice.is_some()
        && ((playback.audio_speed - speed).abs() > f32::EPSILON
            || playback.audio_looping != playback.looping)
    {
        stop_audio(playback, Some(audio_state));
    }

    match playback.state {
        PlaybackState::Playing if speed > 0.0 => {
            if playback.audio_voice.is_none() {
                let start_seconds = if playback.clock.is_finite() {
                    playback.clock.max(0.0)
                } else {
                    0.0
                };
                let total_frames = track
                    .samples
                    .len()
                    .checked_div(usize::from(track.channels.max(1)))
                    .unwrap_or(0);
                let start_frame = (start_seconds * f64::from(track.sample_rate))
                    .min(total_frames as f64)
                    .round() as u64;
                let command = AudioCommand::PlayVoice {
                    voice_id: VoiceId(voice_id),
                    source: VoiceSource::Buffer,
                    bus: BusId(0),
                    priority: 200,
                    clip_data: track.samples.clone(),
                    clip_sample_rate: track.sample_rate,
                    clip_channels: track.channels,
                    start_frame,
                    fade_in_samples: 0,
                    volume: 1.0,
                    pitch: speed,
                    pan: 0.0,
                    looping: playback.looping,
                    spatial: None,
                };
                if audio_state.command_tx.send(command).is_ok() {
                    playback.audio_voice = Some(voice_id);
                    playback.audio_start_samples = Some(now);
                    playback.audio_start_position = playback.clock;
                    playback.audio_speed = speed;
                    playback.audio_looping = playback.looping;
                    playback.audio_paused = false;
                    playback.audio_pause_started = None;
                }
            } else if let Some(voice) = playback.audio_voice.filter(|_| playback.audio_paused) {
                if audio_state
                    .command_tx
                    .send(AudioCommand::ResumeVoice {
                        voice_id: VoiceId(voice),
                    })
                    .is_ok()
                {
                    if let (Some(start), Some(paused_at)) = (
                        playback.audio_start_samples.as_mut(),
                        playback.audio_pause_started.take(),
                    ) {
                        *start = start.saturating_add(now.saturating_sub(paused_at));
                    }
                    playback.audio_paused = false;
                }
            }
        }
        PlaybackState::Playing | PlaybackState::Paused => {
            if let Some(voice) = playback.audio_voice {
                if !playback.audio_paused
                    && audio_state
                        .command_tx
                        .send(AudioCommand::PauseVoice {
                            voice_id: VoiceId(voice),
                        })
                        .is_ok()
                {
                    playback.audio_paused = true;
                    playback.audio_pause_started = Some(now);
                }
            }
        }
        PlaybackState::Stopped => stop_audio(playback, Some(audio_state)),
    }

    if playback.state != PlaybackState::Playing || playback.audio_paused {
        return playback.audio_voice.map(|_| playback.clock);
    }

    playback.audio_start_samples.map(|start| {
        playback.audio_start_position
            + now.saturating_sub(start) as f64 / f64::from(output_rate)
                * f64::from(playback.audio_speed)
    })
}

pub(crate) fn reset_audio_after_seek(
    playback: &mut VideoPlayback,
    audio_state: Option<&AudioState>,
) {
    stop_audio(playback, audio_state);
}

pub(crate) fn stop_audio(playback: &mut VideoPlayback, audio_state: Option<&AudioState>) {
    use acacia_audio::{AudioCommand, VoiceId};

    if let Some(voice) = playback.audio_voice.take() {
        if let Some(audio_state) = audio_state {
            let _ = audio_state.command_tx.send(AudioCommand::StopVoice {
                voice_id: VoiceId(voice),
                fade_ms: 0,
            });
        }
    }
    playback.audio_start_samples = None;
    playback.audio_start_position = playback.clock;
    playback.audio_speed = finite_nonnegative(playback.speed);
    playback.audio_looping = playback.looping;
    playback.audio_paused = false;
    playback.audio_pause_started = None;
    playback.audio_loop_index = 0;
}

fn finite_nonnegative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}
