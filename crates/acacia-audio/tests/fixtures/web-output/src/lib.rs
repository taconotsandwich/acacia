#![cfg(target_arch = "wasm32")]

use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::AudioClockInternal as _;
use std::cell::RefCell;
use std::sync::Arc;

use acacia_app::App;
use acacia_audio::{
    AudioClip, AudioClock, AudioMixer, AudioPlugin, Audio,
    engine::{AudioMixerInternal as _, AudioState}, AudioBusId, AudioPlayOptions,
};
use acacia_loader::plugin::AssetLoaderPlugin;
use wasm_bindgen::prelude::*;

mod deadline;
mod processing;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

#[wasm_bindgen]
pub fn boot() -> Result<(), JsValue> {
    std::panic::set_hook(Box::new(|panic| {
        web_sys::console::error_1(&JsValue::from_str(&panic.to_string()));
    }));
    APP.with_borrow_mut(|slot| {
        if slot.is_some() {
            return Err(JsValue::from_str("audio fixture already booted"));
        }
        deadline::DELAYS.store(0, std::sync::atomic::Ordering::Relaxed);
        deadline::DROPS.store(0, std::sync::atomic::Ordering::Relaxed);
        deadline::PROBES.store(0, std::sync::atomic::Ordering::Relaxed);
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin).add_plugin(AudioPlugin);
        let data: Arc<[f32]> = (0..44_100)
            .map(|frame| (std::f32::consts::TAU * 440.0 * frame as f32 / 44_100.0).sin() * 0.05)
            .collect();
        let clip = AudioClip::buffered(data, 44_100, 1, 44_100, 1.0);
        let voice = AudioState::of_mut(&mut app
            .world.resource_mut::<Audio>())
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        processing::remember(voice);
        *slot = Some(app);
        Ok(())
    })
}

#[wasm_bindgen]
pub fn tick() {
    APP.with_borrow_mut(|slot| {
        if let Some(app) = slot {
            app.run_once();
        }
    });
}

#[wasm_bindgen]
pub fn status() -> String {
    APP.with_borrow(|slot| {
        let Some(app) = slot else {
            return format!("{{\"alive\":false,\"producerDrops\":{}}}",
                deadline::DROPS.load(std::sync::atomic::Ordering::Relaxed));
        };
        let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
        let clock = app.world.resource::<AudioClock>();
        let clock = clock.dsp();
        let diagnostics = state.diagnostics();
        let meter = app.world.resource::<AudioMixer>().bus_meter(AudioBusId::MASTER).expect("master meter");
        format!(
            r#"{{"alive":true,"resumed":{},"samples":{},"rate":{},"peak":{},"callbackDeadlineMisses":{},"outputStarvations":{},"outputUnderrunFrames":{},"starvations":{},"producerDelays":{},"producerProbes":{},"position":{}}}"#,
            state.web_autoplay_resumed(), clock.current_samples(), clock.sample_rate(),
            meter.peak_level(), diagnostics.callback_deadline_misses, diagnostics.output_starvations, diagnostics.output_underrun_frames, diagnostics.stream_starvations,
            deadline::DELAYS.load(std::sync::atomic::Ordering::Relaxed),
            deadline::PROBES.load(std::sync::atomic::Ordering::Relaxed),
            processing::position(&state),
        )
    })
}

#[wasm_bindgen]
pub fn end_session() {
    APP.with_borrow_mut(|slot| {
        *slot = None;
    });
}

#[wasm_bindgen]
pub fn delay_producer() -> Result<(), JsValue> {
    producer_probe(true)
}

#[wasm_bindgen]
pub fn observe_producer_drop() -> Result<(), JsValue> {
    producer_probe(false)
}

fn producer_probe(delayed: bool) -> Result<(), JsValue> {
    APP.with_borrow(|slot| {
        let app = slot
            .as_ref()
            .ok_or_else(|| JsValue::from_str("no play session"))?;
        let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
        let effect = acacia_audio_mixer::effects::chain::PreparedEffect::new(
            Box::new(deadline::DeadlineProbe::new(delayed)),
            &state.memory(),
        )
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
        state
            .try_send(acacia_audio::AudioCommand::SetBusEffect {
                bus: AudioBusId::MASTER,
                slot: 0,
                bypass: false,
                effect: Some(effect),
            })
            .map_err(|_| JsValue::from_str("audio command rejected"))
    })
}
