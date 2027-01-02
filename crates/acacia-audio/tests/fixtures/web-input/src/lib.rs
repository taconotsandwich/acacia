#![cfg(target_arch = "wasm32")]

use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::AudioClockInternal as _;
use std::cell::RefCell;
use std::sync::Arc;

use acacia_app::App;
use acacia_audio::{
    AudioClock, AudioDevices, AudioInput, AudioInputDeviceLost, AudioInputOptions, AudioInputProcessingMode,
    AudioInputProcessingOptions, AudioInputSession, AudioOutputDeviceChanged, AudioOutputDeviceFailed, AudioPlugin,
};
use acacia_loader::plugin::AssetLoaderPlugin;
use wasm_bindgen::prelude::*;

mod manual_stream;
mod midi;
mod midi_allocations;
mod output_mode;

/// One page session: the app and what the page has read from the microphone.
struct Session {
    app: App,
    input: Option<AudioInputSession>,
    scratch: Vec<f32>,
    frames_read: u64,
    discontinuities: u64,
    dropped_frames: u64,
    samples_read: u64,
    peak: f32,
    /// Sum of squares over every sample read, for the running RMS.
    energy: f64,
    read_error: Option<String>,
    lost_notices: u64,
    output_changed: u64,
    output_failed: u64,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

#[wasm_bindgen]
pub fn boot(output_device: Option<String>, manual: bool) -> Result<(), JsValue> {
    std::panic::set_hook(Box::new(|panic| {
        web_sys::console::error_1(&JsValue::from_str(&panic.to_string()));
    }));
    SESSION.with_borrow_mut(|slot| {
        if slot.is_some() {
            return Err(JsValue::from_str("input fixture already booted"));
        }
        let mut app = App::new();
        app.add_resource({
            let mut settings = acacia_audio::AudioMixerSettings::default();
            settings.output_device = output_device;
            settings
        });
        app.add_plugin(AssetLoaderPlugin);
        if manual {
            app.add_plugin(AudioPlugin::without_output());
        } else {
            app.add_plugin(AudioPlugin);
        }
        *slot = Some(Session {
            app,
            input: None,
            scratch: vec![0.0; 16_384],
            frames_read: 0,
            discontinuities: 0,
            dropped_frames: 0,
            samples_read: 0,
            peak: 0.0,
            energy: 0.0,
            read_error: None,
            lost_notices: 0,
            output_changed: 0,
            output_failed: 0,
        });
        Ok(())
    })
}

#[wasm_bindgen]
pub fn request_permission() -> Result<(), JsValue> {
    SESSION.with_borrow_mut(|slot| {
        slot.as_mut()
            .ok_or_else(|| JsValue::from_str("no session"))?
            .app
            .world
            .resource_mut::<AudioInput>()
            .request_permission()
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

fn mode(value: u8) -> Result<AudioInputProcessingMode, JsValue> {
    match value {
        0 => Ok(AudioInputProcessingMode::Disabled),
        1 => Ok(AudioInputProcessingMode::Preferred),
        2 => Ok(AudioInputProcessingMode::Required),
        3 => Ok(AudioInputProcessingMode::RequireDisabled),
        _ => Err(JsValue::from_str("invalid processing mode")),
    }
}

/// Open the default microphone; 0 for `sample_rate` follows the output clock.
#[wasm_bindgen]
pub fn start_capture(
    channels: u16,
    sample_rate: u32,
    latency_ms: u32,
    buffer_size: u32,
    processing: &[u8],
    source_channel: Option<u16>,
) -> Result<(), JsValue> {
    let [echo, noise, gain] = <[u8; 3]>::try_from(processing)
        .map_err(|_| JsValue::from_str("expected echo, noise, and gain processing modes"))?;
    SESSION.with_borrow_mut(|slot| {
        let session = slot.as_mut().ok_or_else(|| JsValue::from_str("no session"))?;
        let clock = AudioClock::from_dsp(Arc::clone(session.app.world.resource::<AudioClock>().dsp()));
        let memory =
            acacia_audio::engine::AudioState::of(&session.app.world.resource::<acacia_audio::Audio>()).memory();
        let options = {
            let processing = AudioInputProcessingOptions::default()
                .with_echo_cancellation(mode(echo)?)
                .with_noise_suppression(mode(noise)?)
                .with_automatic_gain_control(mode(gain)?);
            let mut options = AudioInputOptions::default()
                .with_channels(channels)
                .with_latency_ms(latency_ms)
                .with_buffer_size(buffer_size)
                .with_processing(processing);
            options.source_channel = source_channel;
            options.sample_rate = (sample_rate > 0).then_some(sample_rate);
            options
        };
        let input = session
            .app
            .world
            .resource_mut::<AudioInput>()
            .open(&options, &clock, &memory)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        session.frames_read = 0;
        session.discontinuities = 0;
        session.dropped_frames = 0;
        session.samples_read = 0;
        session.peak = 0.0;
        session.energy = 0.0;
        session.read_error = None;
        session.input = Some(input);
        Ok(())
    })
}

#[wasm_bindgen]
pub fn resume_audio() -> Result<(), JsValue> {
    SESSION.with_borrow(|slot| {
        slot.as_ref()
            .ok_or_else(|| JsValue::from_str("no session"))?
            .app
            .world
            .resource::<AudioClock>()
            .dsp()
            .resume_session()
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn pause_mixer(paused: bool) {
    SESSION.with_borrow(|slot| {
        if let Some(session) = slot {
            session.app.world.resource::<AudioClock>().dsp().set_paused(paused);
        }
    });
}

#[wasm_bindgen]
pub fn watch_devices(enabled: bool) -> Result<(), JsValue> {
    SESSION.with_borrow_mut(|slot| {
        let session = slot.as_mut().ok_or_else(|| JsValue::from_str("no session"))?;
        let mut devices = session.app.world.resource_mut::<AudioDevices>();
        if enabled {
            devices.watch().map_err(|error| JsValue::from_str(&error.to_string()))
        } else {
            devices.unwatch();
            Ok(())
        }
    })
}

#[wasm_bindgen]
pub fn refresh_devices() -> Result<(), JsValue> {
    SESSION.with_borrow(|slot| {
        slot.as_ref()
            .ok_or_else(|| JsValue::from_str("no session"))?
            .app
            .world
            .resource::<AudioDevices>()
            .refresh()
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn stop_capture() {
    SESSION.with_borrow_mut(|slot| {
        if let Some(session) = slot {
            session.input = None;
        }
    });
}

/// Run one frame and drain the ring into the running meter.
#[wasm_bindgen]
pub fn tick() {
    SESSION.with_borrow_mut(|slot| {
        let Some(session) = slot else {
            return;
        };
        session.app.run_once();
        let world = &session.app.world;
        session.lost_notices += world
            .read_events::<AudioInputDeviceLost>()
            .map_or(0, |events| events.len() as u64);
        session.output_changed += world
            .read_events::<AudioOutputDeviceChanged>()
            .map_or(0, |events| events.len() as u64);
        session.output_failed += world
            .read_events::<AudioOutputDeviceFailed>()
            .map_or(0, |events| events.len() as u64);
        let Some(input) = session.input.as_mut() else {
            return;
        };
        let channels = input.format().map_or(1, |format| usize::from(format.channels));
        loop {
            let read = input.read(&mut session.scratch);
            match read {
                Ok(read) if read.frames == 0 => break,
                Ok(read) => {
                    session.discontinuities += u64::from(read.discontinuous);
                    session.dropped_frames += read.dropped_frames;
                    let frames = read.frames;
                    let samples = frames * channels;
                    for &value in &session.scratch[..samples] {
                        session.peak = session.peak.max(value.abs());
                        session.energy += f64::from(value) * f64::from(value);
                    }
                    session.frames_read += frames as u64;
                    session.samples_read += samples as u64;
                }
                Err(error) => {
                    session.read_error = Some(error.to_string());
                    break;
                }
            }
        }
    });
}

fn json_string(value: &str) -> String {
    let mut escaped = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            ch if ch < ' ' => escaped.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => escaped.push(ch),
        }
    }
    escaped.push('"');
    escaped
}

fn json_option(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_string(), json_string)
}

#[wasm_bindgen]
pub fn status() -> String {
    SESSION.with_borrow(|slot| {
        let Some(session) = slot else {
            return "{\"alive\":false}".to_string();
        };
        let input = session.input.as_ref();
        let clock = session.app.world.resource::<AudioClock>();
        let clock = clock.dsp();
        let format = input.and_then(AudioInputSession::format).map_or_else(
            || "null".to_string(),
            |format| {
                format!(
                    "{{\"deviceId\":{},\"deviceName\":{},\"deviceSampleRate\":{},\"deviceChannels\":{},\"sampleRate\":{},\"channels\":{}}}",
                    json_string(&format.device_id),
                    json_string(&format.device_name),
                    format.device_sample_rate,
                    format.device_channels,
                    format.sample_rate,
                    format.channels,
                )
            },
        );
        let processing = input.and_then(AudioInputSession::processing_status).map_or_else(|| "null".to_string(), |value| format!("{{\"echo\":{},\"noise\":{},\"gain\":{}}}", value.echo_cancellation as u8, value.noise_suppression as u8, value.automatic_gain_control as u8));
        let permission = session.app.world.resource::<AudioInput>().permission() as u8;
        let permission_error = json_option(session.app.world.resource::<AudioInput>().permission_error());
        let devices = session.app.world.resource::<AudioDevices>();
        let device_names = devices.list().iter().map(|device| json_string(&device.name)).collect::<Vec<_>>().join(",");
        let device_generation = devices.generation();
        let position = input.map_or_else(Default::default, AudioInputSession::position);
        let diagnostics = input.map_or_else(Default::default, AudioInputSession::diagnostics);
        let state_audio = session.app.world.resource::<acacia_audio::Audio>();
    let state = acacia_audio::engine::AudioState::of(&state_audio);
        let output_id = json_option(state.output_format().map(|format| format.device_id.as_str()));
        let output_name = json_option(state.output_format().map(|format| format.device_name.as_str()));
        let output_error = json_option(state.output_error());
        let output_has_error = acacia_audio::audio_has_error();
        let selection_supported = state.output_device_selection_supported();
        let output_changed = session.output_changed;
        let output_failed = session.output_failed;
        let rms = if session.samples_read == 0 {
            0.0
        } else {
            (session.energy / session.samples_read as f64).sqrt()
        };
        format!(
            "{{\"alive\":true,\"selectionSupported\":{selection_supported},\"outputHasError\":{output_has_error},\"outputId\":{output_id},\"outputName\":{output_name},\"outputError\":{output_error},\"outputChanged\":{output_changed},\"outputFailed\":{output_failed},\"deviceNames\":[{device_names}],\"deviceGeneration\":{device_generation},\"permission\":{permission},\"permissionError\":{permission_error},\"processing\":{processing},\"capturing\":{},\"format\":{format},\"captured\":{},\"consumed\":{},\"dspSample\":{},\"overflowFrames\":{},\"overflows\":{},\"framesRead\":{},\"discontinuities\":{},\"droppedFrames\":{},\"peak\":{},\"rms\":{},\"error\":{},\"readError\":{},\"lostNotices\":{},\"sessionState\":{},\"paused\":{},\"clockSamples\":{},\"clockRate\":{}}}",
            input.is_some_and(AudioInputSession::is_capturing),
            position.captured,
            position.consumed,
            position.dsp_sample,
            diagnostics.overflow_frames,
            diagnostics.overflows,
            session.frames_read,
            session.discontinuities,
            session.dropped_frames,
            session.peak,
            rms,
            json_option(input.and_then(AudioInputSession::error).as_deref()),
            json_option(session.read_error.as_deref()),
            session.lost_notices,
            clock.session_state() as u8,
            clock.is_paused(),
            clock.current_samples(),
            clock.sample_rate(),
        )
    })
}

#[wasm_bindgen]
pub fn switch_output_device(device: Option<String>) -> Result<(), JsValue> {
    SESSION.with_borrow_mut(|slot| {
        let session = slot.as_mut().ok_or_else(|| JsValue::from_str("no session"))?;
        acacia_audio::engine::AudioState::of_mut(&mut session.app.world.resource_mut::<acacia_audio::Audio>())
            .switch_output_device(device.as_deref(), None)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn end_session() {
    SESSION.with_borrow_mut(|slot| {
        *slot = None;
    });
}

/// Exercise an application replacement while the process output remains owned.
#[wasm_bindgen]
pub fn replace_runtime() {
    SESSION.with_borrow_mut(|slot| {
        if let Some(session) = slot {
            let mut app = App::new();
            app.add_plugin(AssetLoaderPlugin).add_plugin(AudioPlugin);
            session.app = app;
            session.input = None;
            session.output_changed = 0;
            session.output_failed = 0;
        }
    });
}

#[wasm_bindgen]
pub fn set_master_volume(volume: f32) -> Result<(), JsValue> {
    SESSION.with_borrow_mut(|slot| {
        let session = slot.as_mut().ok_or_else(|| JsValue::from_str("no session"))?;
        acacia_audio::engine::AudioState::of_mut(&mut session.app.world.resource_mut::<acacia_audio::Audio>())
            .set_master_volume(volume)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn start_output_tone() -> Result<(), JsValue> {
    SESSION.with_borrow_mut(|slot| {
        let session = slot.as_mut().ok_or_else(|| JsValue::from_str("no session"))?;
        let rate = session.app.world.resource::<AudioClock>().dsp().sample_rate();
        let samples: Vec<f32> = (0..rate)
            .flat_map(|frame| {
                let value = (frame as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5;
                [value, value * 0.25]
            })
            .collect();
        let clip = acacia_audio::AudioClip::buffered(samples.into(), rate, 2, u64::from(rate), 1.0);
        acacia_audio::engine::AudioState::of_mut(&mut session.app.world.resource_mut::<acacia_audio::Audio>())
            .play(&clip, &acacia_audio::AudioPlayOptions::default().with_looping(true))
            .map(|_| ())
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn capture_reserved_bytes() -> u64 {
    SESSION.with_borrow(|slot| {
        let session = slot.as_ref().expect("booted capture fixture");
        acacia_audio::engine::AudioState::of(&session.app.world.resource::<acacia_audio::Audio>())
            .memory()
            .usage(Some(acacia_audio::AudioMemoryCategory::Streams))
            .reserved_bytes
    })
}

#[wasm_bindgen]
pub fn set_capture_budget(bytes: u64) -> Result<(), JsValue> {
    SESSION.with_borrow(|slot| {
        let session = slot.as_ref().expect("booted capture fixture");
        acacia_audio::engine::AudioState::of(&session.app.world.resource::<acacia_audio::Audio>())
            .memory()
            .set_limit(Some(acacia_audio::AudioMemoryCategory::Streams), bytes)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}
