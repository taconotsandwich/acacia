//! Extra outputs, each fed from one bus through a PCM subscription. A tap
//! never reaches into the main stream, so a secondary that fails or falls
//! behind costs the main output nothing.

use std::sync::{Arc, Mutex};

use crate::output::AudioOutputFormat;
use crate::{
    AudioError, AudioMixer, AudioOutputMode, AudioPcmOptions, AudioPcmStatus, BusId,
    SecondaryOutputConfig,
};

use super::super::AudioState;

#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
mod device;
// Only the device stream reads the renderer's device half.
#[cfg_attr(any(target_os = "ios", target_arch = "wasm32"), allow(dead_code))]
mod renderer;

use renderer::{SecondaryRenderer, SecondaryShared};

/// Room for a large main device buffer plus the drift between two clocks.
const CAPACITY_FRAMES: u32 = 16_384;

/// Where a secondary's frames go. Manual output has no device clock to run
/// a second stream against, so the caller that drives `render_into` reads
/// these frames too.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SinkKind {
    Caller,
    Device,
}

enum Sink {
    Caller(Box<Mutex<SecondaryRenderer>>),
    #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
    Device {
        _owner: crate::output::ThreadOwner,
    },
    Stopped,
}

pub(crate) struct SecondaryOutput {
    config: SecondaryOutputConfig,
    bus: BusId,
    shared: Arc<SecondaryShared>,
    format: Option<AudioOutputFormat>,
    sink: Sink,
}

impl SecondaryOutput {
    fn service(&mut self) {
        if let Sink::Caller(renderer) = &mut self.sink {
            renderer
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .publish();
        }
        if self.shared.lost() {
            self.sink = Sink::Stopped;
        }
    }

    pub(crate) fn name(&self) -> &str {
        &self.config.name
    }

    pub(crate) fn bus(&self) -> BusId {
        self.bus
    }

    pub(crate) fn volume_db(&self) -> f32 {
        self.config.volume_db
    }

    pub(crate) fn format(&self) -> Option<&AudioOutputFormat> {
        self.format.as_ref()
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.shared.error()
    }

    pub(crate) fn underrun_frames(&self) -> u64 {
        self.shared.underruns()
    }

    pub(crate) fn written_frames(&self) -> u64 {
        self.shared.written()
    }

    pub(crate) fn status(&self) -> AudioPcmStatus {
        if let Sink::Caller(renderer) = &self.sink {
            renderer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .publish();
        }
        self.shared.status()
    }
}

impl AudioState {
    /// Feed the named output from a bus, post-fader, at `config.volume_db`.
    /// Realtime output opens the device on a stream of its own, at the mix
    /// rate; a device without that rate is refused because secondaries do
    /// not resample. Manual output opens no device, and the caller takes the
    /// frames with `read_secondary_output`. A failure leaves the main output
    /// and every other secondary as they were.
    pub fn open_secondary_output(
        &mut self,
        mixer: &mut AudioMixer,
        config: &SecondaryOutputConfig,
    ) -> Result<(), AudioError> {
        let sink = match self.output_access()?.mode() {
            AudioOutputMode::Realtime => SinkKind::Device,
            AudioOutputMode::Manual => SinkKind::Caller,
        };
        self.open_secondary(mixer, config, sink)
    }

    /// Open a secondary the caller reads, whatever the output's mode.
    #[cfg(test)]
    pub(crate) fn open_secondary_reader(
        &mut self,
        mixer: &mut AudioMixer,
        config: &SecondaryOutputConfig,
    ) -> Result<(), AudioError> {
        self.open_secondary(mixer, config, SinkKind::Caller)
    }

    fn open_secondary(
        &mut self,
        mixer: &mut AudioMixer,
        config: &SecondaryOutputConfig,
        kind: SinkKind,
    ) -> Result<(), AudioError> {
        SecondaryOutputConfig::require_runtime_support()?;
        config.validate()?;
        super::validate_device_request(config.device.as_deref(), config.backend)?;
        if self.secondary_output(&config.name).is_some() {
            return Err(AudioError::InvalidParameter {
                name: "name",
                reason: "a secondary output with this name is already open",
            });
        }
        let bus = mixer
            .find_bus(&config.bus)
            .ok_or(AudioError::InvalidParameter {
                name: "bus",
                reason: "no bus has this name",
            })?;
        let subscription = mixer.subscribe_pcm(
            bus,
            AudioPcmOptions {
                capacity_frames: CAPACITY_FRAMES,
            },
        )?;
        let format = subscription.format();
        let layout = self.mix_layout().unwrap_or_else(|| {
            self.runtime_config
                .resolved_mix_layout(usize::from(format.channels))
        });
        let shared = Arc::new(SecondaryShared::new(config.volume_db));
        let renderer = SecondaryRenderer::new(subscription, Arc::clone(&shared), format);
        let (sink, device) = match kind {
            SinkKind::Caller => (Sink::Caller(Box::new(Mutex::new(renderer))), None),
            SinkKind::Device => {
                let (sink, device) = open_device(config, renderer, &shared, layout, self.memory())?;
                (sink, Some(device))
            }
        };
        self.lanes.output.secondaries.push(SecondaryOutput {
            config: config.clone(),
            bus,
            shared,
            format: device,
            sink,
        });
        Ok(())
    }

    /// Stop and forget the named output. False when none has this name.
    pub fn close_secondary_output(&mut self, name: &str) -> bool {
        let outputs = &mut self.lanes.output.secondaries;
        let Some(index) = outputs.iter().position(|output| output.name() == name) else {
            return false;
        };
        outputs.remove(index);
        true
    }

    pub fn secondary_output_names(&self) -> impl Iterator<Item = &str> {
        self.lanes
            .output
            .secondaries
            .iter()
            .map(SecondaryOutput::name)
    }

    /// The config an open output runs on, with its current volume.
    pub fn secondary_output_config(&self, name: &str) -> Option<&SecondaryOutputConfig> {
        self.secondary_output(name).map(|output| &output.config)
    }

    /// Move the output's volume over a short ramp. The bus and the main
    /// output are not affected.
    pub fn set_secondary_output_volume(
        &mut self,
        name: &str,
        volume_db: f32,
    ) -> Result<(), AudioError> {
        if !volume_db.is_finite() {
            return Err(AudioError::InvalidParameter {
                name: "volume_db",
                reason: "must be finite",
            });
        }
        let output = self
            .lanes
            .output
            .secondaries
            .iter_mut()
            .find(|output| output.config.name == name)
            .ok_or(UNKNOWN)?;
        output.config.volume_db = volume_db;
        output.shared.set_volume_db(volume_db);
        Ok(())
    }

    /// The device and format the output runs on. `None` when the caller reads
    /// it or no output has this name.
    pub fn secondary_output_format(&self, name: &str) -> Option<&AudioOutputFormat> {
        self.secondary_output(name)?.format()
    }

    /// The failure that stopped the output, kept until it is closed. A lost
    /// secondary does not reopen on its own: close it and open it again.
    pub fn secondary_output_error(&self, name: &str) -> Option<String> {
        self.secondary_output(name)?.error()
    }

    /// `finished` once the device was lost, the bus tap ended, or the
    /// renderer behind it was replaced.
    pub fn secondary_output_status(&self, name: &str) -> Option<AudioPcmStatus> {
        self.secondary_output(name).map(SecondaryOutput::status)
    }

    /// Frames a device stream asked for and the bus had not produced yet.
    pub fn secondary_output_underruns(&self, name: &str) -> Option<u64> {
        self.secondary_output(name)
            .map(SecondaryOutput::underrun_frames)
    }

    /// Fill whole interleaved frames at `mix_format` with what the bus
    /// rendered since the last read, and return how many frames were filled.
    /// Only a manual output's secondaries are read this way.
    pub fn read_secondary_output(
        &self,
        name: &str,
        output: &mut [f32],
    ) -> Result<usize, AudioError> {
        let secondary = self.secondary_output(name).ok_or(UNKNOWN)?;
        match &secondary.sink {
            Sink::Caller(renderer) => renderer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .read_checked(output),
            Sink::Stopped => Ok(0),
            #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
            Sink::Device { .. } => Err(AudioError::Device(
                "this secondary output feeds a device".into(),
            )),
        }
    }

    /// Apply device losses the stream threads reported. Runs each frame.
    pub(crate) fn service_secondary_outputs(&mut self) {
        for output in &mut self.lanes.output.secondaries {
            output.service();
        }
    }

    pub(crate) fn secondary_outputs(&self) -> &[SecondaryOutput] {
        &self.lanes.output.secondaries
    }

    fn secondary_output(&self, name: &str) -> Option<&SecondaryOutput> {
        self.lanes
            .output
            .secondaries
            .iter()
            .find(|output| output.name() == name)
    }
}

const UNKNOWN: AudioError = AudioError::InvalidParameter {
    name: "name",
    reason: "no secondary output has this name",
};

#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
fn open_device(
    config: &SecondaryOutputConfig,
    renderer: SecondaryRenderer,
    shared: &Arc<SecondaryShared>,
    layout: crate::SpeakerLayout,
    memory: crate::AudioMemory,
) -> Result<(Sink, AudioOutputFormat), AudioError> {
    device::open(config, renderer, shared, layout, memory)
        .map(|(owner, format)| (Sink::Device { _owner: owner }, format))
        .map_err(|error| AudioError::Device(format!("secondary output '{}': {error}", config.name)))
}

#[cfg(any(target_os = "ios", target_arch = "wasm32"))]
fn open_device(
    config: &SecondaryOutputConfig,
    _renderer: SecondaryRenderer,
    _shared: &Arc<SecondaryShared>,
    _layout: crate::SpeakerLayout,
    _memory: crate::AudioMemory,
) -> Result<(Sink, AudioOutputFormat), AudioError> {
    Err(AudioError::Device(format!(
        "secondary output '{}': this platform has one output stream",
        config.name
    )))
}

#[cfg(all(test, not(any(target_os = "ios", target_arch = "wasm32"))))]
#[path = "../../tests/output_secondary.rs"]
mod tests;
