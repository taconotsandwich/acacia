//! Audio routing and sample-clock synchronization for a playback session.
//!
//! The session owns the voice; this module is the part that talks to the
//! mixer, and the part that turns the mixer's sample cursor into the master
//! position the video clock follows.

use acacia_audio::engine::RawId as _;
use std::sync::Arc;

use acacia_audio::{AudioClock, engine::AudioState};

use crate::audio_settings::VideoAudioSettings;
use crate::audio_stream::AudioDecodeStream;
use crate::clip::VideoClip;
use crate::decode::VideoError;
use crate::session::{MIN_PLAYBACK_SPEED, PlaybackSession, VideoPlaybackState};

pub(crate) fn route_audio_and_master(
    session: &mut PlaybackSession,
    clip: &Arc<VideoClip>,
    voice_id: u32,
    settings: VideoAudioSettings,
    audio_state: Option<&AudioState>,
    audio_clock: Option<&AudioClock>,
) -> Result<Option<f64>, VideoError> {
    reap_retired(session);

    if clip.audio_internal().is_none() {
        let _ = stop_audio(session, audio_state);
        return Ok(None);
    }

    let Some(volume) = settings.mixer_volume() else {
        let _ = stop_audio(session, audio_state);
        return Ok(None);
    };
    let Some(audio_state) = audio_state else {
        return Ok(session.audio.pending_seek);
    };
    if !flush_pending_audio_seek(session, Some(audio_state))? {
        return Ok(session.audio.pending_seek);
    }
    let Some(_) = audio_clock else {
        return Ok(None);
    };
    let speed = effective_audio_speed(session.speed());

    poll_stream(session)?;
    let ended_now = reap_finished_voice(session);
    if ended_now {
        session.audio.natural_end = true;
    }
    if ended_now && session.state() == VideoPlaybackState::Playing && clip.duration.is_finite() && clip.duration > 0.0 {
        return Ok(Some(clip.duration));
    }
    if session.audio.natural_end {
        return Ok(None);
    }

    if session.audio.stream.is_some()
        && ((session.audio.speed - speed).abs() > f32::EPSILON
            || session.audio.looping != session.looping()
            || session.audio.bus != settings.bus()
            || session.audio.priority != settings.priority())
    {
        let _ = stop_audio(session, Some(audio_state));
    }

    match session.state() {
        VideoPlaybackState::Playing if speed > 0.0 => {
            ensure_stream(session, clip, settings, speed)?;
            poll_stream(session)?;

            if session.audio.stream.as_ref().is_some_and(|stream| !stream.is_primed()) {
                pause_for_priming(session, audio_state);
                return Ok(Some(session.position()));
            }

            if session.audio.voice.is_none() {
                start_stream_voice(session, voice_id, settings, volume, speed, audio_state);
            } else if session.audio.paused {
                resume_stream_voice(session, audio_state);
            }
        }
        VideoPlaybackState::Playing | VideoPlaybackState::Paused => {
            pause_for_transport(session, audio_state);
        }
        VideoPlaybackState::Stopped => {
            let _ = stop_audio(session, Some(audio_state));
        }
    }

    if let Some(voice) = session.audio.voice {
        use acacia_audio::{AudioCommand, AudioFade, AudioVoiceId};

        if (session.audio.volume - volume).abs() > f32::EPSILON
            && audio_state
                .try_send(AudioCommand::SetVoiceVolume {
                    voice_id: AudioVoiceId::from_raw(voice),
                    volume,
                    fade: AudioFade::IMMEDIATE,
                })
                .is_ok()
        {
            session.audio.volume = volume;
        }
    }

    if session.state() != VideoPlaybackState::Playing || session.audio.paused {
        return Ok(session.audio.stream.as_ref().map(|_| session.position()));
    }

    Ok(stream_master_position(session))
}

fn ensure_stream(
    session: &mut PlaybackSession,
    clip: &Arc<VideoClip>,
    settings: VideoAudioSettings,
    speed: f32,
) -> Result<(), VideoError> {
    if session.audio.stream.is_some() {
        return Ok(());
    }

    let stream = AudioDecodeStream::for_clip(Arc::clone(clip), session.position(), session.looping())?;
    session.audio.stream = Some(stream);
    session.audio.speed = speed;
    session.audio.looping = session.looping();
    session.audio.bus = settings.bus();
    session.audio.priority = settings.priority();
    session.audio.natural_end = false;
    Ok(())
}

fn start_stream_voice(
    session: &mut PlaybackSession,
    voice_id: u32,
    settings: VideoAudioSettings,
    volume: f32,
    speed: f32,
    audio_state: &AudioState,
) {
    use acacia_audio::{AudioCommand, AudioFade, AudioVoiceId, VoiceStart};

    let Some(stream) = session.audio.stream.as_mut() else {
        return;
    };
    let Some(consumer) = stream.take_consumer() else {
        return;
    };
    let command = AudioCommand::PlayStream {
        voice_id: AudioVoiceId::from_raw(voice_id),
        stream: consumer,
        release: None,
        start: VoiceStart {
            ambisonic: None,
            resample_history: Default::default(),
            mix_matrix: None,
            default_mix_matrix: None,
            time_stretch: None,
            ducking: Default::default(),
            key_off: false,
            preset_pending: false,
            modulators: Default::default(),
            effects: Default::default(),
            sends: Default::default(),
            spatializer: None,
            listeners: Default::default(),
            monitor: None,
            bus: settings.bus(),
            priority: settings.priority().value(),
            protected: false,
            virtualization: Default::default(),
            evicted_voice: None,
            start_at: None,
            start_frame: 0,
            looping: session.looping(),
            loop_region: None,
            fade_in: AudioFade::IMMEDIATE,
            volume,
            playback_rate: speed,
            pan: 0.0,
            spatial: None,
        },
    };
    if audio_state.try_send(command).is_err() {
        discard_unstarted_stream(session);
        return;
    }

    session.audio.voice = Some(voice_id);
    session.audio.start_position = session.position();
    session.audio.last_master_position = session.position();
    session.audio.speed = speed;
    session.audio.looping = session.looping();
    session.audio.paused = false;
    session.audio.bus = settings.bus();
    session.audio.priority = settings.priority();
    session.audio.volume = volume;
}

fn resume_stream_voice(session: &mut PlaybackSession, audio_state: &AudioState) {
    use acacia_audio::{AudioCommand, AudioVoiceId};

    let Some(voice) = session.audio.voice else {
        return;
    };
    if audio_state
        .try_send(AudioCommand::ResumeVoice {
            voice_id: AudioVoiceId::from_raw(voice),
        })
        .is_err()
    {
        return;
    }

    session.audio.paused = false;
}

fn pause_for_priming(session: &mut PlaybackSession, audio_state: &AudioState) {
    if session.audio.voice.is_some() {
        pause_for_transport(session, audio_state);
    }
}

fn pause_for_transport(session: &mut PlaybackSession, audio_state: &AudioState) {
    use acacia_audio::{AudioCommand, AudioVoiceId};

    let Some(voice) = session.audio.voice.filter(|_| !session.audio.paused) else {
        return;
    };
    if audio_state
        .try_send(AudioCommand::PauseVoice {
            voice_id: AudioVoiceId::from_raw(voice),
        })
        .is_ok()
    {
        session.audio.paused = true;
    }
}

pub(crate) fn reset_audio_after_seek(
    session: &mut PlaybackSession,
    audio_state: Option<&AudioState>,
) -> Result<(), VideoError> {
    let _ = reap_finished_voice(session);
    session.audio.natural_end = false;
    let position = session.position();
    session.audio.start_position = position;
    session.audio.last_master_position = position;
    session.audio.pending_seek = session.audio.stream.as_ref().map(|_| position);

    let _ = flush_pending_audio_seek(session, audio_state)?;
    Ok(())
}

fn flush_pending_audio_seek(
    session: &mut PlaybackSession,
    audio_state: Option<&AudioState>,
) -> Result<bool, VideoError> {
    use acacia_audio::{AudioCommand, AudioVoiceId};

    let Some(position) = session.audio.pending_seek else {
        return Ok(true);
    };
    if let Some(voice) = session.audio.voice.filter(|_| !session.audio.paused) {
        let Some(audio_state) = audio_state else {
            return Ok(false);
        };
        if audio_state
            .try_send(AudioCommand::PauseVoice {
                voice_id: AudioVoiceId::from_raw(voice),
            })
            .is_err()
        {
            return Ok(false);
        }
        session.audio.paused = true;
    }
    if let Some(stream) = session.audio.stream.as_mut() {
        stream.seek(position)?;
    }
    session.audio.pending_seek = None;
    Ok(true)
}

pub(crate) fn stop_audio(session: &mut PlaybackSession, audio_state: Option<&AudioState>) -> bool {
    use acacia_audio::{AudioCommand, AudioFade, AudioVoiceId};

    let voice = session.audio.voice;
    if let Some(voice) = voice {
        let Some(audio_state) = audio_state else {
            return false;
        };
        if audio_state
            .try_send(AudioCommand::StopVoice {
                voice_id: AudioVoiceId::from_raw(voice),
                fade: AudioFade::IMMEDIATE,
            })
            .is_err()
        {
            return false;
        }
    }
    let voice = session.audio.voice.take();

    if let Some(mut stream) = session.audio.stream.take() {
        stream.stop_decoding();
        if voice.is_some() {
            session.audio.retired_streams.push(stream);
        } else {
            session.audio.retired_underrun_frames = session
                .audio
                .retired_underrun_frames
                .saturating_add(stream.underrun_frames());
        }
    }
    reset_route_state(session);
    reap_retired(session);
    true
}

pub(crate) fn underrun_frames(session: &PlaybackSession) -> u64 {
    let active = session
        .audio
        .stream
        .as_ref()
        .map_or(0, AudioDecodeStream::underrun_frames);
    session.audio.retired_streams.iter().fold(
        session.audio.retired_underrun_frames.saturating_add(active),
        |total, stream| total.saturating_add(stream.underrun_frames()),
    )
}

fn poll_stream(session: &mut PlaybackSession) -> Result<(), VideoError> {
    if let Some(stream) = session.audio.stream.as_mut() {
        stream.poll()?;
    }
    Ok(())
}

fn reap_finished_voice(session: &mut PlaybackSession) -> bool {
    let finished = session.audio.voice.is_some()
        && session
            .audio
            .stream
            .as_ref()
            .is_some_and(|stream| stream.is_claimed() && !stream.is_active());
    if !finished {
        return false;
    }

    session.audio.voice = None;
    let mut stream = session
        .audio
        .stream
        .take()
        .expect("a routed voice owns its decode stream");
    let ended = stream.voice_ended_current_generation();
    stream.stop_decoding();
    session.audio.retired_streams.push(stream);
    reset_route_state(session);
    ended
}

fn discard_unstarted_stream(session: &mut PlaybackSession) {
    if let Some(mut stream) = session.audio.stream.take() {
        stream.stop_decoding();
        session.audio.retired_underrun_frames = session
            .audio
            .retired_underrun_frames
            .saturating_add(stream.underrun_frames());
    }
    reset_route_state(session);
}

fn reap_retired(session: &mut PlaybackSession) {
    let mut index = 0;
    while index < session.audio.retired_streams.len() {
        let finished = session.audio.retired_streams[index].is_released();
        if !finished {
            index += 1;
            continue;
        }
        let stream = session.audio.retired_streams.swap_remove(index);
        session.audio.retired_underrun_frames = session
            .audio
            .retired_underrun_frames
            .saturating_add(stream.underrun_frames());
    }
}

fn reset_route_state(session: &mut PlaybackSession) {
    session.audio.start_position = session.position();
    session.audio.last_master_position = session.position();
    session.audio.speed = effective_audio_speed(session.speed());
    session.audio.looping = session.looping();
    session.audio.paused = false;
    session.audio.pending_seek = None;
    session.audio.natural_end = false;
    session.reset_loop_index();
}

fn finite_nonnegative(value: f32) -> f32 {
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

fn effective_audio_speed(value: f32) -> f32 {
    let speed = finite_nonnegative(value);
    if speed > 0.0 {
        speed.max(MIN_PLAYBACK_SPEED)
    } else {
        0.0
    }
}

fn stream_master_position(session: &mut PlaybackSession) -> Option<f64> {
    let stream = session.audio.stream.as_ref()?;
    if let Some(cursor) = stream.cursor() {
        let position =
            session.audio.start_position + cursor.consumed_frames as f64 / f64::from(stream.sample_rate().max(1));
        session.audio.last_master_position = position.max(session.audio.last_master_position);
    }
    Some(session.audio.last_master_position)
}

#[cfg(test)]
#[path = "tests/audio_route/mod.rs"]
mod tests;
