use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use coreaudio::audio_unit::{AudioUnit, Element, Scope};
use mach2::mach_time::{mach_absolute_time, mach_timebase_info, mach_timebase_info_data_t};
use objc2_audio_toolbox::{
    AURenderCallbackStruct, AudioUnitRender, AudioUnitRenderActionFlags,
    kAudioOutputUnitProperty_SetInputCallback, kAudioUnitProperty_MaximumFramesPerSlice,
};
use objc2_avf_audio::AVAudioSession;
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp, AudioTimeStampFlags};

use super::{Callback, Port};
use crate::input::shared::{CaptureBuffers, Destination};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::input::timestamp::AudioTimestampSource;
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
test_access! {

pub(super) struct Capture {
    unit: objc2_audio_toolbox::AudioUnit,
    channels: usize,
    numerator: u32,
    denominator: u32,
    latency: u64,
    last_time: u64,
    failure: Arc<AtomicI32>,
    wake: crossbeam_channel::Sender<()>,
    ready: Arc<AtomicBool>,
    buffers: CaptureBuffers,
}
}

impl Capture {
    pub(super) fn install(
        unit: &mut AudioUnit,
        config: cpal::StreamConfig,
        inputs: &[&Port],
        failure: Arc<AtomicI32>,
        wake: crossbeam_channel::Sender<()>,
        ready: Arc<AtomicBool>,
    ) -> Result<Box<Self>, AudioError> {
        let frames: u32 = unit
            .get_property(
                kAudioUnitProperty_MaximumFramesPerSlice,
                Scope::Global,
                Element::Output,
            )
            .map_err(|error| AudioError::Device(error.to_string()))?;
        if frames == 0 || frames > 65_536 {
            return Err(AudioError::Device(
                "Apple capture slice capacity is invalid".into(),
            ));
        }
        let mut timebase = mach_timebase_info_data_t { numer: 0, denom: 0 };
        // SAFETY: the timebase output is writable and remains live for this call.
        if unsafe { mach_timebase_info(&mut timebase) } != 0 || timebase.denom == 0 {
            return Err(AudioError::Device(
                "Apple capture host timebase unavailable".into(),
            ));
        }
        let buffers = CaptureBuffers::new(
            frames,
            super::format(config),
            inputs.iter().map(|port| {
                let Callback::Input(callback) = &port.callback else {
                    unreachable!()
                };
                Destination {
                    format: acacia_audio_mixer::pcm::AudioPcmFormat {
                        channels: if port.processing.as_ref().unwrap().source_channel.is_some() {
                            1
                        } else {
                            port.config.channels
                        },
                        ..super::format(port.config)
                    },
                    source_channel: port.processing.as_ref().unwrap().source_channel,
                    callback,
                    memory: port
                        .processing
                        .as_ref()
                        .unwrap()
                        .shared
                        .memory()
                        .expect("capture was opened with an audio memory owner"),
                }
            }),
            size_of::<Self>(),
        )?;
        // SAFETY: session properties are read outside the callback on its owner.
        let session = unsafe { AVAudioSession::sharedInstance() };
        // SAFETY: latency properties are read on the session owner, outside the callback.
        let latency = unsafe { session.inputLatency() + session.IOBufferDuration() };
        let mut capture = Box::new(Self {
            unit: *unit.as_ref(),
            channels: usize::from(config.channels),
            numerator: timebase.numer,
            denominator: timebase.denom,
            latency: (latency.max(0.0) * 1_000_000_000.0) as u64,
            last_time: 0,
            failure,
            wake,
            ready,
            buffers,
        });
        let callback = AURenderCallbackStruct {
            inputProc: Some(receive),
            inputProcRefCon: (&mut *capture as *mut Self).cast(),
        };
        unit.set_property(
            kAudioOutputUnitProperty_SetInputCallback,
            Scope::Global,
            Element::Output,
            Some(&callback),
        )
        .map_err(|error| AudioError::Device(error.to_string()))?;
        Ok(capture)
    }

    fn fail(&self, status: i32) -> i32 {
        if self
            .failure
            .compare_exchange(0, status, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = self.wake.try_send(());
        }
        status
    }
}

/// # Safety
/// `context` must point to the live boxed `Capture` registered with the unit,
/// and `flags` and `timestamp` must be the unit-supplied callback arguments.
unsafe extern "C-unwind" fn receive(
    context: NonNull<c_void>,
    flags: NonNull<AudioUnitRenderActionFlags>,
    timestamp: NonNull<AudioTimeStamp>,
    bus: u32,
    frames: u32,
    _output: *mut AudioBufferList,
) -> i32 {
    // SAFETY: the boxed context outlives this serialized unit callback; Duplex
    // stops and disposes the unit before releasing it. No callback storage grows.
    let capture = unsafe { &mut *context.cast::<Capture>().as_ptr() };
    let samples = frames as usize * capture.channels;
    if samples > capture.buffers.samples.len() {
        return capture.fail(-10874);
    }
    let mut buffers = AudioBufferList {
        mNumberBuffers: 1,
        mBuffers: [AudioBuffer {
            mNumberChannels: capture.channels as u32,
            mDataByteSize: (samples * size_of::<f32>()) as u32,
            mData: capture.buffers.samples.as_mut_ptr().cast(),
        }],
    };
    // SAFETY: the buffer list describes preallocated interleaved f32 storage
    // large enough for this slice, and the unit is initialized for that format.
    let status = unsafe {
        AudioUnitRender(
            capture.unit,
            flags.as_ptr(),
            timestamp,
            bus,
            frames,
            NonNull::from(&mut buffers),
        )
    };
    if status != 0 {
        return capture.fail(status);
    }
    if !capture.ready.load(Ordering::Acquire) {
        return 0;
    }
    // SAFETY: the unit supplies a live timestamp for the duration of this callback.
    let timestamp = unsafe { timestamp.as_ref() };
    let (ticks, source) = if timestamp
        .mFlags
        .contains(AudioTimeStampFlags::HostTimeValid)
    {
        (timestamp.mHostTime, AudioTimestampSource::Host)
    } else {
        (
            // SAFETY: `mach_absolute_time` has no preconditions.
            unsafe { mach_absolute_time() },
            AudioTimestampSource::Estimated,
        )
    };
    let now = (u128::from(ticks) * u128::from(capture.numerator) / u128::from(capture.denominator))
        .min(u128::from(u64::MAX)) as u64;
    let host_time_nanos = now.saturating_sub(capture.latency).max(capture.last_time);
    capture.last_time = host_time_nanos;
    let time = CaptureTimestamp {
        host_time_nanos,
        callback_delay_nanos: now.saturating_sub(host_time_nanos),
        source,
    };
    for sink in &mut capture.buffers.sinks {
        if let Ok(mut callback) = sink.callback.try_lock() {
            sink.adapter.push(
                &capture.buffers.samples[..samples],
                time,
                |samples, time| callback(samples, time),
            );
        }
    }
    0
}
