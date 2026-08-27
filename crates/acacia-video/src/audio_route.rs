//! Audio routing and sample-clock synchronization for a playback session.
//!
//! The session owns the voice; this module is the part that talks to the
//! mixer, and the part that turns the mixer's sample cursor into the master
//! position the video clock follows.

use acacia_audio::{AudioClock, AudioState};

use crate::audio_settings::VideoAudioSettings;
use crate::clip::VideoClip;
use crate::session::{PlaybackSession, PlaybackState};

pub(crate) fn route_audio_and_master(
    session: &mut PlaybackSession,
    clip: &VideoClip,
    voice_id: u32,
    settings: VideoAudioSettings,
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
    let speed = finite_nonnegative(session.speed());

    // A surface with its audio switched off holds no voice, so there is no
    // master to follow and the clock falls back to engine time -- the same
    // answer a silent clip gives.
    let Some(volume) = settings.mixer_volume() else {
        stop_audio(session, Some(audio_state));
        return None;
    };

    // Bus and priority are chosen when a voice starts and cannot be changed on
    // one that is running, so a change to either restarts it -- the rule speed
    // and looping already follow.
    if session.audio.voice.is_some()
        && ((session.audio.speed - speed).abs() > f32::EPSILON
            || session.audio.looping != session.looping()
            || session.audio.bus != settings.bus()
            || session.audio.priority != settings.priority())
    {
        stop_audio(session, Some(audio_state));
    }

    match session.state() {
        PlaybackState::Playing if speed > 0.0 => {
            if session.audio.voice.is_none() {
                let start_seconds = if session.position().is_finite() {
                    session.position().max(0.0)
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
                    bus: BusId(settings.bus()),
                    priority: settings.priority(),
                    clip_data: track.samples.clone(),
                    clip_sample_rate: track.sample_rate,
                    clip_channels: track.channels,
                    start_frame,
                    fade_in_samples: 0,
                    volume,
                    pitch: speed,
                    pan: 0.0,
                    looping: session.looping(),
                    spatial: None,
                };
                if audio_state.command_tx.send(command).is_ok() {
                    session.audio.voice = Some(voice_id);
                    session.audio.start_samples = Some(now);
                    session.audio.start_position = session.position();
                    session.audio.speed = speed;
                    session.audio.looping = session.looping();
                    session.audio.paused = false;
                    session.audio.pause_started = None;
                    session.audio.bus = settings.bus();
                    session.audio.priority = settings.priority();
                    session.audio.volume = volume;
                }
            } else if let Some(voice) = session.audio.voice.filter(|_| session.audio.paused) {
                if audio_state
                    .command_tx
                    .send(AudioCommand::ResumeVoice {
                        voice_id: VoiceId(voice),
                    })
                    .is_ok()
                {
                    if let (Some(start), Some(paused_at)) = (
                        session.audio.start_samples.as_mut(),
                        session.audio.pause_started.take(),
                    ) {
                        *start = start.saturating_add(now.saturating_sub(paused_at));
                    }
                    session.audio.paused = false;
                }
            }
        }
        PlaybackState::Playing | PlaybackState::Paused => {
            if let Some(voice) = session.audio.voice {
                if !session.audio.paused
                    && audio_state
                        .command_tx
                        .send(AudioCommand::PauseVoice {
                            voice_id: VoiceId(voice),
                        })
                        .is_ok()
                {
                    session.audio.paused = true;
                    session.audio.pause_started = Some(now);
                }
            }
        }
        PlaybackState::Stopped => stop_audio(session, Some(audio_state)),
    }

    // Gain is the one setting a running voice can be handed, and it is sent
    // only when it differs from what that voice was last told. Muting is a gain
    // of zero rather than a stop, so the sample cursor the clock follows keeps
    // running and unmuting does not have to find the picture again.
    if let Some(voice) = session.audio.voice {
        if (session.audio.volume - volume).abs() > f32::EPSILON
            && audio_state
                .command_tx
                .send(AudioCommand::SetVoiceVolume {
                    voice_id: VoiceId(voice),
                    volume,
                    fade_ms: 0,
                })
                .is_ok()
        {
            session.audio.volume = volume;
        }
    }

    if session.state() != PlaybackState::Playing || session.audio.paused {
        return session.audio.voice.map(|_| session.position());
    }

    session.audio.start_samples.map(|start| {
        session.audio.start_position
            + now.saturating_sub(start) as f64 / f64::from(output_rate)
                * f64::from(session.audio.speed)
    })
}

pub(crate) fn reset_audio_after_seek(
    session: &mut PlaybackSession,
    audio_state: Option<&AudioState>,
) {
    stop_audio(session, audio_state);
}

pub(crate) fn stop_audio(session: &mut PlaybackSession, audio_state: Option<&AudioState>) {
    use acacia_audio::{AudioCommand, VoiceId};

    if let Some(voice) = session.audio.voice.take() {
        if let Some(audio_state) = audio_state {
            let _ = audio_state.command_tx.send(AudioCommand::StopVoice {
                voice_id: VoiceId(voice),
                fade_ms: 0,
            });
        }
    }
    session.audio.start_samples = None;
    session.audio.start_position = session.position();
    session.audio.speed = finite_nonnegative(session.speed());
    session.audio.looping = session.looping();
    session.audio.paused = false;
    session.audio.pause_started = None;
    session.reset_loop_index();
}

fn finite_nonnegative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}
