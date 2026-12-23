//! The registry as cpal's host, device and stream.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Data, DeviceDescription, DeviceDescriptionBuilder, DeviceDirection, DeviceId, Error, ErrorKind, FrameCount, HostId,
    InputCallbackInfo, OutputCallbackInfo, SampleFormat, StreamConfig, StreamInstant, SupportedBufferSize,
    SupportedStreamConfig, SupportedStreamConfigRange,
};

use super::realtime::{DataCallback, Direction, ErrorCallback};
use super::session::{DriverInfo, DriverSource, OpenStream, Registry};

/// The ASIO drivers of this machine, one device each.
pub(super) struct Host<S: DriverSource> {
    registry: Arc<Registry<S>>,
    /// The id cpal gives the host this one is wrapped in.
    id: HostId,
}

impl<S: DriverSource> Host<S> {
    pub(super) const fn new(registry: Arc<Registry<S>>, id: HostId) -> Self {
        Self { registry, id }
    }

    fn device(&self, (name, info): (Arc<str>, Arc<DriverInfo>)) -> Device<S> {
        Device {
            registry: self.registry.clone(),
            host: self.id,
            name,
            info,
        }
    }

    /// The running driver if it has the direction, else the first that does.
    fn default_device(&self, direction: Direction) -> Option<Device<S>> {
        let found = self.registry.active(direction).or_else(|| {
            let mut names = self.registry.names().ok()?.into_iter();
            names.find_map(|name| {
                self.registry
                    .info(&name)
                    .filter(|(_, info)| info.side(direction).channels > 0)
            })
        })?;
        Some(self.device(found))
    }
}

/// Loads one driver per step, so a search stops at the one it wants. Drivers
/// that cannot be used are passed over.
pub(super) struct Devices<S: DriverSource> {
    host: Host<S>,
    names: std::vec::IntoIter<String>,
}

impl<S: DriverSource> Iterator for Devices<S> {
    type Item = Device<S>;

    fn next(&mut self) -> Option<Self::Item> {
        let found = self.names.find_map(|name| self.host.registry.info(&name))?;
        Some(self.host.device(found))
    }
}

impl<S: DriverSource> HostTrait for Host<S> {
    type Devices = Devices<S>;
    type Device = Device<S>;

    fn is_available() -> bool {
        true
    }

    fn devices(&self) -> Result<Self::Devices, Error> {
        Ok(Devices {
            names: self.registry.names()?.into_iter(),
            host: Self::new(self.registry.clone(), self.id),
        })
    }

    fn default_input_device(&self) -> Option<Self::Device> {
        self.default_device(Direction::Input)
    }

    fn default_output_device(&self) -> Option<Self::Device> {
        self.default_device(Direction::Output)
    }
}

pub(super) struct Device<S: DriverSource> {
    registry: Arc<Registry<S>>,
    host: HostId,
    name: Arc<str>,
    info: Arc<DriverInfo>,
}

impl<S: DriverSource> Device<S> {
    /// A config per rate and channel count. A running driver offers only what
    /// it runs at, which every stream on it has to share.
    fn configs(&self, direction: Direction) -> Result<Vec<SupportedStreamConfigRange>, Error> {
        let (channels, format) = self.layout(direction)?;
        let shared = self.registry.shared(&self.name);
        let buffer = self.buffer(shared.map(|(_, frames)| frames));
        let rates = match &shared {
            Some((rate, _)) => std::slice::from_ref(rate),
            None => &self.info.rates,
        };
        Ok(rates
            .iter()
            .flat_map(|rate| {
                (1..=channels)
                    .map(move |channels| SupportedStreamConfigRange::new(channels, *rate, *rate, buffer, format))
            })
            .collect())
    }

    fn default_config(&self, direction: Direction) -> Result<SupportedStreamConfig, Error> {
        let (channels, format) = self.layout(direction)?;
        let shared = self.registry.shared(&self.name);
        let rate = shared.map_or(self.info.rate, |(rate, _)| rate);
        let buffer = self.buffer(shared.map(|(_, frames)| frames));
        Ok(SupportedStreamConfig::new(channels, rate, buffer, format))
    }

    fn layout(&self, direction: Direction) -> Result<(u16, SampleFormat), Error> {
        let side = self.info.side(direction);
        side.sample
            .map(|sample| (side.channels, sample.format()))
            .ok_or_else(|| {
                Error::with_message(
                    ErrorKind::UnsupportedOperation,
                    format!("The ASIO driver has no usable channels for {direction:?}"),
                )
            })
    }

    fn buffer(&self, shared: Option<FrameCount>) -> SupportedBufferSize {
        let (min, max) = shared.map_or((self.info.sizes.min, self.info.sizes.max), |frames| (frames, frames));
        SupportedBufferSize::Range { min, max }
    }

    fn open(
        &self,
        config: StreamConfig,
        format: SampleFormat,
        callback: DataCallback,
        on_error: ErrorCallback,
    ) -> Result<Stream<S>, Error> {
        Ok(Stream {
            stream: self.registry.open(&self.name, config, format, callback, on_error)?,
            registry: self.registry.clone(),
        })
    }
}

impl<S: DriverSource> Clone for Device<S> {
    fn clone(&self) -> Self {
        Self {
            registry: self.registry.clone(),
            host: self.host,
            name: self.name.clone(),
            info: self.info.clone(),
        }
    }
}

impl<S: DriverSource> PartialEq for Device<S> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl<S: DriverSource> Eq for Device<S> {}

impl<S: DriverSource> Hash for Device<S> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

impl<S: DriverSource> fmt::Debug for Device<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("AsioDevice").field(&self.name).finish()
    }
}

impl<S: DriverSource> fmt::Display for Device<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

impl<S: DriverSource> DeviceTrait for Device<S> {
    type SupportedInputConfigs = std::vec::IntoIter<SupportedStreamConfigRange>;
    type SupportedOutputConfigs = std::vec::IntoIter<SupportedStreamConfigRange>;
    type Stream = Stream<S>;

    fn description(&self) -> Result<DeviceDescription, Error> {
        let has = |direction| self.info.side(direction).channels > 0;
        let direction = match (has(Direction::Input), has(Direction::Output)) {
            (true, true) => DeviceDirection::Duplex,
            (true, false) => DeviceDirection::Input,
            (false, true) => DeviceDirection::Output,
            (false, false) => DeviceDirection::Unknown,
        };
        Ok(DeviceDescriptionBuilder::new(&*self.name)
            .driver(&*self.name)
            .direction(direction)
            .build())
    }

    fn id(&self) -> Result<DeviceId, Error> {
        Ok(DeviceId::new(self.host, &*self.name))
    }

    fn supported_input_configs(&self) -> Result<Self::SupportedInputConfigs, Error> {
        Ok(self.configs(Direction::Input)?.into_iter())
    }

    fn supported_output_configs(&self) -> Result<Self::SupportedOutputConfigs, Error> {
        Ok(self.configs(Direction::Output)?.into_iter())
    }

    fn default_input_config(&self) -> Result<SupportedStreamConfig, Error> {
        self.default_config(Direction::Input)
    }

    fn default_output_config(&self) -> Result<SupportedStreamConfig, Error> {
        self.default_config(Direction::Output)
    }

    /// ASIO has no way to give up on a driver that is opening, so there is no timeout.
    fn build_input_stream_raw<D, E>(
        &self,
        config: StreamConfig,
        sample_format: SampleFormat,
        data_callback: D,
        error_callback: E,
        _timeout: Option<Duration>,
    ) -> Result<Self::Stream, Error>
    where
        D: FnMut(&Data, &InputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        let callback = DataCallback::Input(Box::new(data_callback));
        self.open(config, sample_format, callback, Box::new(error_callback))
    }

    /// ASIO has no way to give up on a driver that is opening, so there is no timeout.
    fn build_output_stream_raw<D, E>(
        &self,
        config: StreamConfig,
        sample_format: SampleFormat,
        data_callback: D,
        error_callback: E,
        _timeout: Option<Duration>,
    ) -> Result<Self::Stream, Error>
    where
        D: FnMut(&mut Data, &OutputCallbackInfo) + Send + 'static,
        E: FnMut(Error) + Send + 'static,
    {
        let callback = DataCallback::Output(Box::new(data_callback));
        self.open(config, sample_format, callback, Box::new(error_callback))
    }
}

/// An open stream, paused until played. Dropping it closes it.
pub(super) struct Stream<S: DriverSource> {
    registry: Arc<Registry<S>>,
    stream: OpenStream,
}

impl<S: DriverSource> Stream<S> {
    fn set_playing(&self, playing: bool) -> Result<(), Error> {
        self.registry.valid()?;
        self.stream.state.playing.store(playing, Ordering::Release);
        Ok(())
    }
}

impl<S: DriverSource> StreamTrait for Stream<S> {
    fn play(&self) -> Result<(), Error> {
        self.set_playing(true)
    }

    fn pause(&self) -> Result<(), Error> {
        self.set_playing(false)
    }

    fn buffer_size(&self) -> Result<FrameCount, Error> {
        self.registry.valid()?;
        Ok(self.stream.frames)
    }

    fn now(&self) -> StreamInstant {
        self.registry.now()
    }
}

impl<S: DriverSource> Drop for Stream<S> {
    fn drop(&mut self) {
        self.registry.close(&self.stream);
    }
}

#[cfg(test)]
#[path = "../../tests/backend/asio/host.rs"]
mod tests;
