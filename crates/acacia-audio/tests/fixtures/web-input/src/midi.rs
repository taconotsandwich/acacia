use acacia_app::App;
use acacia_audio::{AudioClock, AudioPlugin, AudioState};
use acacia_audio_ffi::ffi_types::{
    FfiMidiAccessStatus, FfiMidiDecoderStatus, FfiMidiInputInfo, FfiMidiInputStatus,
    FfiMidiOutputStatus, FfiMidiQueueStatus,
};
use acacia_audio_ffi::*;
use acacia_ffi_abi::Out;
use acacia_loader::plugin::AssetLoaderPlugin;
use acacia_scripting_core::{
    error_buffer::peek_last_error, ffi::world_ptr::enter_world, StatusCode,
};
use wasm_bindgen::prelude::*;

const DECODER_IDLE: FfiMidiDecoderStatus = FfiMidiDecoderStatus {
    messages: 0,
    malformed: 0,
    oversized: 0,
    partial_bytes: 0,
};

const QUEUE_IDLE: FfiMidiQueueStatus = FfiMidiQueueStatus {
    pending_bytes: 0,
    accepted: 0,
    dispatched: 0,
    cancelled: 0,
    rejected: 0,
    late: 0,
    pending: 0,
    active: 0,
};

fn error(value: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&value.to_string())
}
fn check(status: StatusCode) -> Result<(), JsValue> {
    if status == StatusCode::Ok {
        Ok(())
    } else {
        Err(error(peek_last_error()))
    }
}
fn text(read: impl Fn(*mut u8, i32) -> i32) -> Result<String, JsValue> {
    let count = read(std::ptr::null_mut(), 0);
    if count < 0 {
        return Err(error(peek_last_error()));
    }
    let mut bytes = vec![0; count as usize];
    if read(bytes.as_mut_ptr(), count) != count {
        return Err(error("MIDI metadata read failed"));
    }
    String::from_utf8(bytes).map_err(error)
}
fn device_error(id: u64) -> Result<Option<String>, JsValue> {
    let text = text(|out, capacity| {
        // SAFETY: `text` passes a null destination with zero capacity or one
        // holding `capacity` writable bytes.
        unsafe { acacia_audio_midi_device_text(id, 2, out, capacity) }
    })?;
    Ok((!text.is_empty()).then_some(text))
}

#[wasm_bindgen]
pub fn midi_access() -> Result<String, JsValue> {
    let mut info = FfiMidiAccessStatus {
        state: 0,
        sysex_enabled: 0,
    };
    let mut snapshot = 0;
    check(acacia_audio_midi_access_snapshot(
        Out::from(&mut info),
        Out::from(&mut snapshot),
    ))?;
    let result = (|| {
        let state = [
            "Unsupported",
            "Undetermined",
            "Pending",
            "Granted",
            "Denied",
            "Failed",
        ]
        .get(info.state as usize)
        .ok_or_else(|| error("unknown access state"))?;
        let detail = text(|out, capacity| {
            // SAFETY: `text` passes a null destination with zero capacity or
            // one holding `capacity` writable bytes.
            unsafe { acacia_audio_midi_access_error(snapshot, out, capacity) }
        })?;
        Ok(format!(
            "{{\"state\":{},\"sysex\":{},\"error\":{}}}",
            super::json_string(state),
            info.sysex_enabled != 0,
            super::json_option((!detail.is_empty()).then_some(detail.as_str()))
        ))
    })();
    check(acacia_audio_midi_release(snapshot))?;
    result
}

#[wasm_bindgen]
pub fn midi_request(sysex: bool) -> Result<(), JsValue> {
    check(acacia_audio_midi_request_access(u8::from(sysex)))
}

#[wasm_bindgen]
pub fn midi_ports(input: bool) -> Result<String, JsValue> {
    let mut snapshot = 0;
    let mut count = 0;
    check(acacia_audio_midi_ports_snapshot(
        u8::from(!input),
        Out::from(&mut snapshot),
        Out::from(&mut count),
    ))?;
    let result = (0..count)
        .map(|index| {
            text(|out, capacity| {
                // SAFETY: `text` passes a null destination with zero capacity
                // or one holding `capacity` writable bytes.
                unsafe { acacia_audio_midi_port_text(snapshot, index, 0, out, capacity) }
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|ports| {
            format!(
                "[{}]",
                ports
                    .iter()
                    .map(|port| super::json_string(port))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        });
    check(acacia_audio_midi_release(snapshot))?;
    result
}

#[wasm_bindgen]
pub struct MidiProbe {
    app: App,
    inputs: Vec<u64>,
    outputs: Vec<u64>,
    schedules: Vec<u64>,
}

impl MidiProbe {
    fn with<T>(&mut self, call: impl FnOnce() -> Result<T, JsValue>) -> Result<T, JsValue> {
        enter_world(&mut self.app.world, |_| call())
            .unwrap_or_else(|| Err(error("MIDI probe world is already borrowed")))
    }
}

#[wasm_bindgen]
impl MidiProbe {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        std::panic::set_hook(Box::new(|panic| web_sys::console::error_1(&error(panic))));
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin)
            .add_plugin(AudioPlugin::without_output());
        app.world.resource::<AudioClock>().0.advance(100);
        Self {
            app,
            inputs: Vec::new(),
            outputs: Vec::new(),
            schedules: Vec::new(),
        }
    }

    pub fn input(&mut self, id: &str) -> Result<usize, JsValue> {
        let mut handle = 0;
        self.with(|| {
            // SAFETY: `id` is a live string of the length passed with it.
            check(unsafe {
                acacia_audio_midi_input_open(
                    id.as_ptr(),
                    id.len() as i32,
                    2,
                    16,
                    Out::from(&mut handle),
                )
            })
        })?;
        self.inputs.push(handle);
        Ok(self.inputs.len() - 1)
    }
    pub fn output(&mut self, id: &str) -> Result<usize, JsValue> {
        let mut handle = 0;
        self.with(|| {
            // SAFETY: `id` is a live string of the length passed with it.
            check(unsafe {
                acacia_audio_midi_output_open(
                    id.as_ptr(),
                    id.len() as i32,
                    8,
                    128,
                    Out::from(&mut handle),
                )
            })
        })?;
        self.outputs.push(handle);
        Ok(self.outputs.len() - 1)
    }
    pub fn close_input(&mut self, index: usize) -> Result<(), JsValue> {
        let id = self.inputs[index];
        self.with(|| check(acacia_audio_midi_device_close(id)))
    }
    pub fn close_output(&mut self, index: usize) -> Result<(), JsValue> {
        let id = self.outputs[index];
        self.with(|| check(acacia_audio_midi_device_close(id)))
    }
    pub fn input_status(&mut self, index: usize) -> Result<String, JsValue> {
        let id = self.inputs[index];
        self.with(|| {
            let mut status = FfiMidiInputStatus {
                decoder: DECODER_IDLE,
                dropped: 0,
                buffered_bytes: 0,
                buffered: 0,
                flags: 0,
            };
            check(acacia_audio_midi_input_status(id, Out::from(&mut status)))?;
            Ok(format!(
                "{{\"connected\":{},\"closed\":{},\"buffered\":{},\"dropped\":{},\"oversized\":{},\"error\":{}}}",
                status.flags & 4 != 0,
                status.flags & 1 != 0,
                status.buffered,
                status.dropped,
                status.decoder.oversized,
                super::json_option(device_error(id)?.as_deref())
            ))
        })
    }
    pub fn output_status(&mut self, index: usize) -> Result<String, JsValue> {
        let id = self.outputs[index];
        self.with(|| {
            let mut status = FfiMidiOutputStatus {
                queue: QUEUE_IDLE,
                sent: 0,
                failed: 0,
                flags: 0,
            };
            check(acacia_audio_midi_output_status(id, Out::from(&mut status)))?;
            Ok(format!("{{\"connected\":{},\"closed\":{},\"sent\":{},\"failed\":{},\"pending\":{},\"cancelled\":{},\"late\":{},\"error\":{}}}",
                status.flags & 2 != 0,status.flags & 1 != 0,status.sent,status.failed,status.queue.pending,status.queue.cancelled,status.queue.late,
                super::json_option(device_error(id)?.as_deref())))
        })
    }
    pub fn read(&mut self, index: usize, size: usize) -> Result<String, JsValue> {
        let id = self.inputs[index];
        self.with(|| {
            let mut bytes = vec![0; size];
            let mut info = FfiMidiInputInfo {
                timestamp_micros: 0,
                dsp_sample: 0,
                byte_count: 0,
                clock_paused: 0,
            };
            // SAFETY: `bytes` holds `size` initialized, writable bytes.
            let count = unsafe {
                acacia_audio_midi_input_read(
                    id,
                    bytes.as_mut_ptr(),
                    size as i32,
                    Out::from(&mut info),
                )
            };
            if count < 0 {
                return Err(error(peek_last_error()));
            }
            if count as usize > size {
                return Err(error("MIDI input destination is too short"));
            }
            Ok(if count == 0 {
                "null".into()
            } else {
                format!(
                    "{{\"bytes\":{:?},\"sample\":{},\"timestamp\":{},\"paused\":{}}}",
                    &bytes[..count as usize],
                    info.dsp_sample,
                    info.timestamp_micros,
                    info.clock_paused != 0
                )
            })
        })
    }
    pub fn schedule(&mut self, output: usize, at: u64, bytes: &[u8]) -> Result<usize, JsValue> {
        let id = self.outputs[output];
        let mut schedule = 0;
        self.with(|| {
            // SAFETY: `bytes` is a live slice of the length passed with it.
            check(unsafe {
                acacia_audio_midi_output_schedule(
                    id,
                    0,
                    at,
                    bytes.as_ptr(),
                    bytes.len() as i32,
                    Out::from(&mut schedule),
                )
            })
        })?;
        self.schedules.push(schedule);
        Ok(self.schedules.len() - 1)
    }
    pub fn cancel(&mut self, output: usize, schedule: usize) -> Result<bool, JsValue> {
        let (id, schedule) = (self.outputs[output], self.schedules[schedule]);
        self.with(|| match acacia_audio_midi_output_cancel(id, schedule) {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(error(peek_last_error())),
        })
    }
    pub fn pause(&self, paused: bool) {
        self.app.world.resource::<AudioClock>().0.set_paused(paused);
    }
    pub fn advance(&self, frames: u64) {
        self.app.world.resource::<AudioClock>().0.advance(frames);
    }
    pub fn reserved_bytes(&self) -> u64 {
        self.app
            .world
            .resource::<AudioState>()
            .memory()
            .usage(None)
            .reserved_bytes
    }
    pub fn limit_bytes(&self, bytes: u64) -> Result<(), JsValue> {
        self.app
            .world
            .resource::<AudioState>()
            .memory()
            .set_limit(None, bytes)
            .map_err(error)
    }
    pub fn release_input(&mut self, index: usize) -> Result<(), JsValue> {
        let id = self.inputs[index];
        self.with(|| check(acacia_audio_midi_device_release(id)))?;
        self.inputs[index] = 0;
        Ok(())
    }
    pub fn release_output(&mut self, index: usize) -> Result<(), JsValue> {
        let id = self.outputs[index];
        self.with(|| check(acacia_audio_midi_device_release(id)))?;
        self.outputs[index] = 0;
        Ok(())
    }
    pub fn retire(&self) -> bool {
        self.app.world.resource::<AudioState>().request_stop_all()
    }
}
