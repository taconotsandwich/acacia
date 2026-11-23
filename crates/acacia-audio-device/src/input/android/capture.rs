use acacia_audio_mixer::input::AudioInputOptionsInternal;
use acacia_audio_mixer::input::processing::AudioInputProcessingVerificationInternal;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jni::Env;
use jni::objects::{JObject, JValue};

use super::java::call;
use super::record::Record;
use super::{Ready, device};
use crate::input::android_recovery::Recovery;
use acacia_audio_mixer::clock::DspClock;
use acacia_audio_mixer::input::ring::capture_ring;
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingStatus, input::timestamp::AudioTimestampSource,
    input::types::AudioInputOptions,
};

const READ_NON_BLOCKING: i32 = 1;
const ERROR_DEAD_OBJECT: i32 = -6;

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    rate: u32,
    memory: &acacia_audio_core::AudioMemory,
    buffers: &mut Option<acacia_audio_core::memory::MemoryReservation>,
    stop: &AtomicBool,
    status: &Mutex<AudioInputProcessingStatus>,
    ready: &mut Option<Ready>,
) -> Result<(), String> {
    let session = crate::session::Session::for_clock(&clock).clone();
    session
        .ensure_platform()
        .map_err(|error| error.to_string())?;
    if session.suspended() {
        return Err("cannot open capture while the audio session is suspended".into());
    }
    let record = Record::open(env, activity, options, rate, false)?;
    *status.lock().unwrap_or_else(PoisonError::into_inner) = record.status(env);
    let ring = options.capacity_frames(record.rate).and_then(|capacity| {
        capture_ring(
            capacity,
            usize::from(options.capture_channels(record.channels)?),
            record.rate,
            clock,
            memory,
        )
    });
    let (mut writer, reader) = match ring {
        Ok(pair) => pair,
        Err(error) => {
            if let Some(ready) = ready.take() {
                let _ = ready.send(Err(error));
            }
            return Ok(());
        }
    };
    let samples = record.chunk * usize::from(record.channels);
    // Record::open bounds chunks to 1048576 frames and mono/stereo. These
    // two payloads are the Java transfer array and the Rust read buffer.
    *buffers = match memory.reserve(
        acacia_audio_core::AudioMemoryCategory::Streams,
        (samples * size_of::<f32>() * 2) as u64,
    ) {
        Ok(reservation) => Some(reservation),
        Err(error) => {
            if let Some(ready) = ready.take() {
                let _ = ready.send(Err(error));
            }
            return Ok(());
        }
    };
    let array = call(env, |env| env.new_float_array(samples))?;
    let timestamp = call(env, |env| {
        env.new_object(
            jni::jni_str!("android/media/AudioTimestamp"),
            jni::jni_sig!("()V"),
            &[],
        )
    })?;
    let mut block = vec![0.0; samples];
    let shared = writer.shared();
    let mut epoch = session.capture_epoch();
    if session.suspended() {
        return Err("audio session was interrupted while opening capture".into());
    }
    record.start(env)?;
    let format = record.format(env, options.device.as_deref())?;
    let mut recovery_options = options.clone();
    recovery_options.device = Some(format.id.clone());
    recovery_options.channels = format.channels;
    let rate = format.sample_rate;
    let channels = usize::from(format.channels);
    let route = device::routed_id(env, record.object())?;
    if ready
        .take()
        .expect("one ready notification")
        .send(Ok((reader, format)))
        .is_err()
    {
        return Ok(());
    }
    let mut record = Some(record);
    let mut recovery = Recovery::default();
    let mut frames = 0_u64;
    let mut running = true;
    let mut next_check = Instant::now();
    let outcome = (|| {
        while !stop.load(Ordering::Acquire) {
            if shared.suspended() {
                if running {
                    if let Some(active) = &record
                        && let Err(error) = active.stop(env)
                    {
                        record.take();
                        recovery.failed(error, Instant::now());
                    }
                    running = false;
                }
                std::thread::park_timeout(Duration::from_millis(10));
                continue;
            }
            let current_epoch = session.capture_epoch();
            if record.is_none() {
                if !recovery.attempt(Instant::now())? {
                    std::thread::park_timeout(Duration::from_millis(10));
                    continue;
                }
                let reopened = (|| {
                    let reopened = Record::open(env, activity, &recovery_options, rate, true)?;
                    reopened.start(env)?;
                    reopened.format(env, recovery_options.device.as_deref())?;
                    Ok::<_, String>(reopened)
                })();
                match reopened {
                    Ok(reopened) => record = Some(reopened),
                    Err(error) => {
                        recovery.failed(error, Instant::now());
                        continue;
                    }
                }
                running = true;
                frames = 0;
                epoch = current_epoch;
                writer.shared().report_discontinuity(false);
                next_check = Instant::now();
            } else if !running || current_epoch != epoch {
                // A loss/gain pair between reads must discard buffered PCM.
                // AudioRecord restarts its timestamp frame count on start.
                let active = record.as_ref().expect("capture is open");
                let restarted = (|| {
                    if running {
                        active.stop(env)?;
                    }
                    active.start(env)
                })();
                if let Err(error) = restarted {
                    record.take();
                    running = false;
                    recovery.failed(error, Instant::now());
                    continue;
                }
                frames = 0;
                epoch = current_epoch;
                running = true;
                writer.shared().report_discontinuity(false);
                next_check = Instant::now();
            }
            if session.suspended() || session.capture_epoch() != epoch {
                continue;
            }
            let active = record.as_ref().expect("capture is open");
            if Instant::now() >= next_check {
                let actual = active.status(env);
                *status.lock().unwrap_or_else(PoisonError::into_inner) = actual;
                options
                    .processing
                    .verify(actual)
                    .map_err(|error| error.to_string())?;
                if route.is_some() && device::routed_id(env, active.object())? != route {
                    return Err("Android input route changed".into());
                }
                next_check = Instant::now() + Duration::from_millis(100);
            }
            let count = call(env, |env| {
                env.call_method(
                    active.object(),
                    jni::jni_str!("read"),
                    jni::jni_sig!("([FIII)I"),
                    &[
                        (&array).into(),
                        JValue::Int(0),
                        JValue::Int(samples as i32),
                        JValue::Int(READ_NON_BLOCKING),
                    ],
                )?
                .i()
            })?;
            if session.suspended() || session.capture_epoch() != epoch {
                continue;
            }
            if count == ERROR_DEAD_OBJECT {
                record.take();
                running = false;
                recovery.failed("Android AudioRecord was invalidated".into(), Instant::now());
                continue;
            }
            if count < 0 {
                return Err(format!("Android AudioRecord read failed ({count})"));
            }
            if count == 0 {
                std::thread::park_timeout(Duration::from_millis(1));
                continue;
            }
            let count = count as usize;
            if count > samples || !count.is_multiple_of(channels) {
                return Err("Android AudioRecord returned an invalid sample count".into());
            }
            call(env, |env| array.get_region(env, 0, &mut block[..count]))?;
            let block_frames = count / channels;
            let time = capture_time(env, active.object(), &timestamp, frames, block_frames, rate)?;
            if session.suspended() || session.capture_epoch() != epoch {
                continue;
            }
            let delivered = if let Some(channel) = options.source_channel {
                for frame in 0..block_frames {
                    block[frame] = block[frame * channels + usize::from(channel)];
                }
                block_frames
            } else {
                count
            };
            writer.write_at(&block[..delivered], time);
            recovery.captured(Instant::now());
            frames = frames.saturating_add(block_frames as u64);
        }
        Ok(())
    })();
    if let Err(error) = &outcome {
        writer.shared().report_lost(error.clone());
    }
    outcome
}

fn capture_time(
    env: &mut Env<'_>,
    record: &JObject<'_>,
    timestamp: &JObject<'_>,
    frames: u64,
    count: usize,
    rate: u32,
) -> Result<CaptureTimestamp, String> {
    let available = call(env, |env| {
        env.call_method(
            record,
            jni::jni_str!("getTimestamp"),
            jni::jni_sig!("(Landroid/media/AudioTimestamp;I)I"),
            &[timestamp.into(), JValue::Int(0)],
        )?
        .i()
    })? == 0;
    let now = call(env, |env| {
        env.call_static_method(
            jni::jni_str!("java/lang/System"),
            jni::jni_str!("nanoTime"),
            jni::jni_sig!("()J"),
            &[],
        )?
        .j()
    })?
    .max(0) as u64;
    let (first, source) = if available {
        let position = call(env, |env| {
            env.get_field(
                timestamp,
                jni::jni_str!("framePosition"),
                jni::jni_sig!("J"),
            )?
            .j()
        })?;
        let nanos = call(env, |env| {
            env.get_field(timestamp, jni::jni_str!("nanoTime"), jni::jni_sig!("J"))?
                .j()
        })?;
        let first = i128::from(nanos)
            + (i128::from(frames) - i128::from(position)) * 1_000_000_000 / i128::from(rate);
        (
            first.clamp(0, i128::from(u64::MAX)) as u64,
            AudioTimestampSource::Host,
        )
    } else {
        (
            now.saturating_sub(count as u64 * 1_000_000_000 / u64::from(rate)),
            AudioTimestampSource::Estimated,
        )
    };
    Ok(CaptureTimestamp {
        host_time_nanos: first,
        callback_delay_nanos: now.saturating_sub(first),
        source,
    })
}
