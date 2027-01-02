use acacia_audio::engine::AudioClipInternal;
use std::cell::Cell;

use acacia_audio::{
    Audio, AudioClip, AudioEffect, AudioEffectConfig, AudioFade, AudioPlayOptions, AudioTimeStretchOptions,
    AudioVoiceId, AudioTimeStretchQuality, engine::AudioState,
};
use wasm_bindgen::prelude::*;

thread_local! {
    static VOICE: Cell<Option<AudioVoiceId>> = const { Cell::new(None) };
    static EFFECT: Cell<Option<AudioEffect>> = const { Cell::new(None) };
}

pub(super) fn remember(voice: AudioVoiceId) {
    VOICE.set(Some(voice));
    EFFECT.set(None);
}

pub(super) fn position(state: &AudioState) -> f64 {
    VOICE
        .get()
        .and_then(|voice| state.voice_monitor(voice))
        .map_or(0.0, |monitor| monitor.played_seconds())
}

fn error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

#[wasm_bindgen]
pub fn start_processing(quality: u8, effect: bool) -> Result<u32, JsValue> {
    super::APP.with_borrow_mut(|slot| {
        let app = slot.as_mut().ok_or_else(|| error("no play session"))?;
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        if let Some(voice) = VOICE.take() {
            state.stop(voice, AudioFade::IMMEDIATE).map_err(error)?;
        }
        let samples = (0..44_100 * 4)
            .map(|frame| {
                (std::f64::consts::TAU * 440.0 * frame as f64 / 44_100.0).sin() as f32 * 0.05
            })
            .collect();
        let clip = AudioClip::buffered(samples, 44_100, 1, 44_100 * 4, 1.0);
        let quality = AudioTimeStretchQuality::try_from(quality).map_err(error)?;
        let voice = state
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    time_stretch: if effect {
                        AudioTimeStretchOptions::default()
                    } else {
                        AudioTimeStretchOptions {
                            tempo: 0.75,
                            transpose_semitones: 12.0,
                            quality,
                        }
                    },
                    ..Default::default()
                },
            )
            .map_err(error)?;
        remember(voice);
        if effect {
            let handle = state
                .add_effect(
                    voice,
                    &AudioEffectConfig::PitchShift {
                        semitones: 12.0,
                        mix: 1.0,
                    },
                )
                .map_err(error)?;
            EFFECT.set(Some(handle));
            Ok(state.effect_latency_frames(handle).unwrap_or_default() as u32)
        } else {
            let lookahead = state.time_stretch_lookahead_frames(voice).map_err(error)?;
            if lookahead != acacia_audio::engine::max_lookahead_frames(quality) {
                return Err(error("incorrect time-stretch lookahead"));
            }
            Ok(lookahead)
        }
    })
}

#[wasm_bindgen]
pub fn change_processing() -> Result<(), JsValue> {
    super::APP.with_borrow_mut(|slot| {
        let app = slot.as_mut().ok_or_else(|| error("no play session"))?;
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        if let Some(handle) = EFFECT.get() {
            state.set_effect_param(handle, 0, -12.0).map_err(error)
        } else {
            let voice = VOICE.get().ok_or_else(|| error("no processed voice"))?;
            state.set_tempo(voice, 1.5).map_err(error)?;
            state.set_transpose_semitones(voice, -12.0).map_err(error)
        }
    })
}
