use coreaudio::audio_unit::audio_format::LinearPcmFlags;
use coreaudio::audio_unit::render_callback::{Args, data};
use coreaudio::audio_unit::{AudioUnit, Element, IOType, SampleFormat, Scope, StreamFormat};
use objc2_audio_toolbox::{
    kAUVoiceIOProperty_BypassVoiceProcessing, kAUVoiceIOProperty_VoiceProcessingEnableAGC,
    kAudioOutputUnitProperty_EnableIO, kAudioUnitProperty_MaximumFramesPerSlice,
};
use objc2_avf_audio::AVAudioSession;

use super::{Callback, Port, Processor, capture, device_error};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

pub(super) struct Duplex {
    pub(super) processor: Processor,
    unit: Option<AudioUnit>,
    session: std::sync::Weak<crate::session::Session>,
    // The unit must stop and release the callback before this storage is freed.
    _capture: Option<Box<capture::Capture>>,
}

impl Duplex {
    pub(super) fn open(
        output: Option<&Port>,
        inputs: &[&Port],
        failure: Arc<AtomicI32>,
        wake: crossbeam_channel::Sender<()>,
        owner: &Arc<crate::session::Session>,
        processor: Processor,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let config = output.or_else(|| inputs.first().copied()).unwrap().config;
        // SAFETY: session configuration runs only on the shared I/O owner.
        let session = unsafe { AVAudioSession::sharedInstance() };
        // This is a preference; the host may retain its current quantum. The
        // prepared output transport adapts to the actual callback frame count.
        if let cpal::BufferSize::Fixed(frames) = config.buffer_size {
            // SAFETY: the preference is set on the shared session by its I/O owner.
            let _ = unsafe {
                session.setPreferredIOBufferDuration_error(
                    f64::from(frames) / f64::from(config.sample_rate),
                )
            };
        }
        let kind = match processor {
            Processor::Remote => IOType::RemoteIO,
            Processor::Voice { .. } => IOType::VoiceProcessingIO,
        };
        let mut unit = AudioUnit::new_uninitialized(kind)
            .map_err(|error| device_error(format!("Apple {processor:?} creation: {error}")))?;
        unit.set_property(
            kAudioOutputUnitProperty_EnableIO,
            Scope::Input,
            Element::Input,
            Some(&u32::from(!inputs.is_empty())),
        )
        .map_err(|error| device_error(format!("Apple enable capture: {error}")))?;
        // Keep the render side available for a common duplex clock and, when
        // enabled, the voice processor's playback reference. Capture alone emits silence.
        unit.set_property(
            kAudioOutputUnitProperty_EnableIO,
            Scope::Output,
            Element::Output,
            Some(&1u32),
        )
        .map_err(|error| device_error(format!("Apple enable output: {error}")))?;
        unit.set_property(
            kAudioUnitProperty_MaximumFramesPerSlice,
            Scope::Global,
            Element::Output,
            Some(&4096u32),
        )
        .map_err(|error| device_error(format!("Apple slice capacity: {error}")))?;
        unit.set_stream_format(stream_format(config), Scope::Input, Element::Output)
            .map_err(|error| device_error(format!("Apple output format: {error}")))?;
        let callback = output.map(|port| match &port.callback {
            Callback::Output(callback) => callback.clone(),
            _ => unreachable!(),
        });
        let ready = Arc::new(AtomicBool::new(false));
        let render_ready = ready.clone();
        unit.set_render_callback(move |args: Args<data::Interleaved<f32>>| {
            args.data.buffer.fill(0.0);
            if !render_ready.load(Ordering::Acquire) {
                return Ok(());
            }
            if let Some(callback) = &callback
                && let Ok(mut callback) = callback.try_lock()
            {
                callback(args.data.buffer);
            }
            Ok(())
        })
        .map_err(|error| device_error(format!("Apple render callback: {error}")))?;
        if let Some(input) = inputs.first() {
            unit.set_stream_format(stream_format(input.config), Scope::Output, Element::Input)
                .map_err(|error| device_error(format!("Apple input format: {error}")))?;
        }
        let mut duplex = Self {
            processor,
            unit: Some(unit),
            session: Arc::downgrade(owner),
            _capture: None,
        };
        if let Some(input) = inputs.first() {
            duplex._capture = Some(capture::Capture::install(
                duplex.unit.as_mut().unwrap(),
                input.config,
                inputs,
                failure,
                wake,
                ready.clone(),
            )?);
        }
        let unit = duplex.unit.as_mut().unwrap();
        unit.initialize().map_err(|error| {
            device_error(format!("Apple {processor:?} initialization: {error}"))
        })?;
        if let Processor::Voice { gain } = processor {
            let _ = unit.set_property(
                kAUVoiceIOProperty_BypassVoiceProcessing,
                Scope::Global,
                Element::Input,
                Some(&0u32),
            );
            let _ = unit.set_property(
                kAUVoiceIOProperty_VoiceProcessingEnableAGC,
                Scope::Global,
                Element::Input,
                Some(&u32::from(gain)),
            );
        }
        unit.start()
            .map_err(|error| device_error(format!("Apple {processor:?} start: {error}")))?;
        let status = duplex.status();
        super::verify(inputs, status)?;
        super::publish(inputs, status, processor == Processor::Remote);
        ready.store(true, Ordering::Release);
        Ok(duplex)
    }
    test_access! {

        pub(super) fn status(&self) -> acacia_audio_mixer::input::processing::AudioInputProcessingStatus {
            if self.processor == Processor::Remote {
                return crate::input::ios::processing::status();
            }
            let unit = self.unit.as_ref().unwrap();
            let bypass = unit
                .get_property::<u32>(
                    kAUVoiceIOProperty_BypassVoiceProcessing,
                    Scope::Global,
                    Element::Input,
                )
                .ok();
            let gain = unit
                .get_property::<u32>(
                    kAUVoiceIOProperty_VoiceProcessingEnableAGC,
                    Scope::Global,
                    Element::Input,
                )
                .ok();
            crate::input::processing::apple::voice_status(bypass, gain)
        }
    }
}

fn stream_format(config: cpal::StreamConfig) -> StreamFormat {
    StreamFormat {
        sample_rate: f64::from(config.sample_rate),
        sample_format: SampleFormat::F32,
        flags: LinearPcmFlags::IS_FLOAT | LinearPcmFlags::IS_PACKED,
        channels: u32::from(config.channels),
    }
}

impl Drop for Duplex {
    fn drop(&mut self) {
        if let Some(mut unit) = self.unit.take() {
            let _ = unit.stop();
            let _ = unit.uninitialize();
            drop(unit);
            if let Some(session) = self.session.upgrade() {
                session.capture_restarted();
            }
        }
    }
}
