use super::*;
use acacia_audio_core::engine::Validate;
use acacia_audio_spatial::BuiltInSpatializer;

pub trait AudioConfigInternal: Sized {
    fn resolved_mix_layout(&self, default_channels: usize) -> acacia_audio_core::AudioSpeakerLayout;

    fn validate(&self) -> Result<(), SettingsError>;
}

impl AudioConfigInternal for AudioMixerSettings {
    fn resolved_mix_layout(&self, default_channels: usize) -> acacia_audio_core::AudioSpeakerLayout {
        self.mix_layout.clone().unwrap_or_else(|| {
            acacia_audio_core::AudioSpeakerLayout::for_channels(
                default_channels.clamp(1, acacia_audio_core::MAX_AUDIO_CHANNELS) as u16,
            )
            .expect("bounded mixer channels")
        })
    }

    fn validate(&self) -> Result<(), SettingsError> {
        for (field, value) in [
            ("sample_rate", self.sample_rate),
            ("buffer_size", self.buffer_size),
            ("physical_voices", self.physical_voices),
            ("virtual_voices", self.virtual_voices),
        ] {
            if value == 0 {
                return Err(SettingsError::InvalidValue {
                    field: field.to_string(),
                    message: "must be greater than zero".to_string(),
                });
            }
        }
        let buffer_size = usize::try_from(self.buffer_size).map_err(|_| SettingsError::InvalidValue {
            field: "buffer_size".to_string(),
            message: format!("{} is outside the usize range", self.buffer_size),
        })?;
        if buffer_size.checked_mul(acacia_audio_core::MAX_AUDIO_CHANNELS).is_none() {
            return Err(SettingsError::InvalidValue {
                field: "buffer_size".to_string(),
                message: "is too large for the maximum mixer channel count".to_string(),
            });
        }
        if self.virtual_voices < self.physical_voices {
            return Err(SettingsError::InvalidValue {
                field: "virtual_voices".to_string(),
                message: "must be greater than or equal to physical_voices".to_string(),
            });
        }
        acacia_audio_codec::stream::buffers::AudioStreamBufferOptions::default()
            .with_ring_ms(self.stream_ring_ms)
            .with_decode_frames(self.stream_decode_frames)
            .with_read_chunk_bytes(self.stream_read_chunk_bytes)
            .with_refill_percent(self.stream_refill_percent)
            .with_prebuffer_percent(self.stream_prebuffer_percent)
            .validate()
            .map_err(|error| SettingsError::InvalidValue {
                field: "stream_buffers".into(),
                message: error.to_string(),
            })?;
        for (field, value, maximum) in [
            ("max_stream_voices", self.max_stream_voices, 256),
            ("physical_voices", self.physical_voices, 256),
            ("virtual_voices", self.virtual_voices, 4096),
        ] {
            if value == 0 || value > maximum {
                return Err(SettingsError::InvalidValue {
                    field: field.into(),
                    message: format!("must be in the range 1..={maximum}"),
                });
            }
        }
        if self.command_queue_capacity == 0 {
            return Err(SettingsError::InvalidValue {
                field: "command_queue_capacity".to_string(),
                message: "must be greater than zero".to_string(),
            });
        }
        if !self.speed_of_sound.is_finite() || self.speed_of_sound <= 0.0 {
            return Err(SettingsError::InvalidValue {
                field: "speed_of_sound".to_string(),
                message: "must be finite and greater than zero".to_string(),
            });
        }
        let Some(spatializer) = BuiltInSpatializer::of(&self.spatializer) else {
            return Err(SettingsError::InvalidValue {
                field: "spatializer".into(),
                message: "must be panning or hrtf; a plugin's is selected at run time".into(),
            });
        };
        if !cfg!(feature = "hrtf") && spatializer == BuiltInSpatializer::Hrtf {
            return Err(SettingsError::InvalidValue {
                field: "spatializer".into(),
                message: "hrtf requires the audio_hrtf build feature".into(),
            });
        }
        if spatializer == BuiltInSpatializer::Hrtf && !(8_000..=192_000).contains(&self.sample_rate) {
            return Err(SettingsError::InvalidValue {
                field: "sample_rate".into(),
                message: "hrtf requires a sample rate between 8 and 192 kHz".into(),
            });
        }
        if self.output_device.as_deref().is_some_and(|id| id.trim().is_empty()) {
            return Err(SettingsError::InvalidValue {
                field: "output_device".into(),
                message: "must name a device or be absent".into(),
            });
        }
        if let Some(backend) = self.output_backend {
            backend
                .validate_device(self.output_device.as_deref())
                .map_err(|error| SettingsError::InvalidValue {
                    field: "output_backend".into(),
                    message: error.to_string(),
                })?;
        }
        let mut names = HashSet::with_capacity(self.buses.len());
        for (index, bus) in self.buses.iter().enumerate() {
            if bus.name.trim().is_empty() {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].name"),
                    message: "cannot be empty".to_string(),
                });
            }
            if bus.name == "Master" {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].name"),
                    message: "Master is reserved for the root mixer bus".to_string(),
                });
            }
            if !names.insert(bus.name.as_str()) {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].name"),
                    message: format!("duplicate bus name '{}'", bus.name),
                });
            }
            if !bus.volume_db.is_finite() {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].volume_db"),
                    message: "must be finite".to_string(),
                });
            }
            validate_hdr(&bus.hdr, || format!("buses[{index}].hdr"))?;
        }
        validate_hdr(&self.master.hdr, || "master.hdr".to_string())?;
        self.bus_bindings
            .validate()
            .map_err(|error| SettingsError::InvalidValue {
                field: "bus_bindings".into(),
                message: error.to_string(),
            })?;
        validate_concurrency(&self.concurrency)?;
        let mut retired = HashSet::with_capacity(self.retired_buses.len());
        for (index, bus) in self.retired_buses.iter().enumerate() {
            let invalid = |message: &str| SettingsError::InvalidValue {
                field: format!("retired_buses[{index}].id"),
                message: message.to_string(),
            };
            if bus.id == 0 {
                return Err(invalid("the Master bus id cannot be retired"));
            }
            if !retired.insert(bus.id) {
                return Err(invalid("retired more than once"));
            }
            if self.buses.iter().any(|active| active.id == Some(bus.id)) {
                return Err(invalid("still used by an active bus"));
            }
        }
        crate::mixer::topology::GraphLayout::with_config(self, |_| Ok(())).map_err(|error| {
            SettingsError::InvalidValue {
                field: "buses".into(),
                message: error.to_string(),
            }
        })?;
        Ok(())
    }
}
