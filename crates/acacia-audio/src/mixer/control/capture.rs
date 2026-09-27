use std::path::Path;

use super::*;
use crate::mixer::capture::{self, AudioCaptureOptions, AudioCaptureStatus, CaptureHandle};

/// The analyzer slot a capture takes on every bus.
const CAPTURE_SLOT: usize = 2;

impl AudioMixer {
    /// Pause or resume an open file. Blocks observed while paused are omitted;
    /// the next resumed block follows the preceding audio without a silent gap.
    pub fn set_capture_paused(&mut self, bus: BusId, paused: bool) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        self.buses[index]
            .capture
            .as_ref()
            .ok_or(AudioError::InvalidParameter {
                name: "capture",
                reason: "no capture is running on the bus",
            })?
            .set_paused(paused)
    }
    /// Write the bus's post-fader output to a WAV file at `path`, at the
    /// output's rate and channel count, until `stop_capture`. The file is
    /// created here; a capture already running on the bus is closed first.
    pub fn start_capture(
        &mut self,
        bus: BusId,
        path: impl AsRef<Path>,
        options: &AudioCaptureOptions,
    ) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let channels = u16::try_from(self.resources.limits.out_channels).map_err(|_| {
            AudioError::InvalidParameter {
                name: "channels",
                reason: "more than a WAV file holds",
            }
        })?;
        let path = path.as_ref();
        let (tap, handle) = capture::start(path, channels, self.resources.sample_rate, options)?;
        let sent = self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: CAPTURE_SLOT,
            analyzer: Some(Box::new(tap)),
        });
        if let Err(error) = sent {
            handle.finish();
            let _ = std::fs::remove_file(path);
            return Err(error);
        }
        if let Some(previous) = self.buses[index].capture.replace(handle) {
            previous.finish();
        }
        Ok(())
    }

    /// Close the bus's file and report where the capture ended, or `None`
    /// when no capture runs on the bus.
    pub fn stop_capture(&mut self, bus: BusId) -> Result<Option<AudioCaptureStatus>, AudioError> {
        let index = self.bus_index(bus)?;
        if self.buses[index].capture.is_none() {
            return Ok(None);
        }
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: CAPTURE_SLOT,
            analyzer: None,
        })?;
        Ok(self.buses[index].capture.take().map(CaptureHandle::finish))
    }

    /// Whether a capture runs on the bus.
    pub fn capture_running(&self, bus: BusId) -> bool {
        self.bus(bus).is_some_and(|info| info.capture.is_some())
    }

    /// Where the bus's capture stands, or `None` without one. A capture
    /// whose writer failed stays until stopped, with its error set.
    pub fn capture_status(&self, bus: BusId) -> Option<AudioCaptureStatus> {
        self.bus(bus)
            .and_then(|info| info.capture.as_ref())
            .map(CaptureHandle::status)
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/capture.rs"]
mod tests;
