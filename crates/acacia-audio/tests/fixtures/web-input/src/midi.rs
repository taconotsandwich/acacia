use acacia_app::App;
use acacia_audio::{
    AudioClock, AudioPlugin, AudioState, MidiDevices, MidiInput, MidiInputOptions, MidiMessage,
    MidiOutput, MidiQueueOptions, MidiScheduleId,
};
use acacia_loader::plugin::AssetLoaderPlugin;
use wasm_bindgen::prelude::*;

fn error(value: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&value.to_string())
}

#[wasm_bindgen]
pub fn midi_access() -> String {
    let status = MidiDevices::access_status();
    format!(
        "{{\"state\":{},\"sysex\":{},\"error\":{}}}",
        super::json_string(&format!("{:?}", status.state)),
        status.sysex_enabled,
        super::json_option(status.last_error.as_deref())
    )
}

#[wasm_bindgen]
pub fn midi_request(sysex: bool) -> Result<(), JsValue> {
    MidiDevices::request_access(sysex).map_err(error)
}

#[wasm_bindgen]
pub fn midi_ports(input: bool) -> Result<String, JsValue> {
    let ports = if input {
        MidiDevices::inputs()
    } else {
        MidiDevices::outputs()
    }
    .map_err(error)?;
    Ok(format!(
        "[{}]",
        ports
            .iter()
            .map(|port| super::json_string(&port.id))
            .collect::<Vec<_>>()
            .join(",")
    ))
}

#[wasm_bindgen]
pub struct MidiProbe {
    app: App,
    inputs: Vec<MidiInput>,
    outputs: Vec<MidiOutput>,
    schedules: Vec<MidiScheduleId>,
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
        let input = MidiInput::open(
            &self.app.world.resource::<AudioState>(),
            id,
            MidiInputOptions {
                capacity: 2,
                max_message_bytes: 16,
            },
        )
        .map_err(error)?;
        self.inputs.push(input);
        Ok(self.inputs.len() - 1)
    }

    pub fn output(&mut self, id: &str) -> Result<usize, JsValue> {
        let output = MidiOutput::open(
            &self.app.world.resource::<AudioState>(),
            id,
            MidiQueueOptions {
                capacity: 8,
                max_bytes: 128,
            },
        )
        .map_err(error)?;
        self.outputs.push(output);
        Ok(self.outputs.len() - 1)
    }

    pub fn close_input(&mut self, index: usize) {
        self.inputs[index].close();
    }
    pub fn close_output(&mut self, index: usize) {
        self.outputs[index].close();
    }

    pub fn input_status(&self, index: usize) -> String {
        let status = self.inputs[index].status();
        format!(
            "{{\"connected\":{},\"closed\":{},\"buffered\":{},\"dropped\":{},\"error\":{}}}",
            status.connected,
            status.closed,
            status.buffered,
            status.dropped,
            super::json_option(status.last_error.as_deref())
        )
    }

    pub fn output_status(&self, index: usize) -> String {
        let status = self.outputs[index].status();
        format!("{{\"connected\":{},\"closed\":{},\"sent\":{},\"failed\":{},\"pending\":{},\"cancelled\":{},\"late\":{},\"error\":{}}}", status.connected, status.closed, status.sent, status.failed, status.queue.pending, status.queue.cancelled, status.queue.late, super::json_option(status.last_error.as_deref()))
    }

    pub fn read(&mut self, index: usize, size: usize) -> Result<String, JsValue> {
        let mut bytes = vec![0; size];
        let info = self.inputs[index].read(&mut bytes).map_err(error)?;
        Ok(match info {
            None => "null".into(),
            Some(info) => format!(
                "{{\"bytes\":{:?},\"sample\":{},\"timestamp\":{},\"paused\":{}}}",
                &bytes[..info.byte_count as usize],
                info.dsp_sample,
                info.timestamp_micros,
                info.clock_paused
            ),
        })
    }

    pub fn schedule(&mut self, output: usize, at: u64, bytes: &[u8]) -> Result<usize, JsValue> {
        let id = self.outputs[output]
            .schedule(at, MidiMessage::new(bytes).map_err(error)?)
            .map_err(error)?;
        self.schedules.push(id);
        Ok(self.schedules.len() - 1)
    }

    pub fn cancel(&self, output: usize, schedule: usize) -> bool {
        self.outputs[output].cancel(self.schedules[schedule])
    }
    pub fn pause(&self, paused: bool) {
        self.app.world.resource::<AudioClock>().0.set_paused(paused);
    }
    pub fn advance(&self, frames: u64) {
        self.app.world.resource::<AudioClock>().0.advance(frames);
    }

    pub fn retire(&self) -> bool {
        self.app.world.resource::<AudioState>().request_stop_all()
    }
}
