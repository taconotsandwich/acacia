use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jni::Env;
use jni::objects::{JObject, JValue};

use super::effects::Effects;
use super::java::{Resource, call};
use super::{Ready, device};
use crate::clock::DspClock;
use crate::input::ring::capture_ring;
use crate::input::timestamp::CaptureTimestamp;
use crate::input::{
    AudioInputOptions, AudioInputProcessingMode as Mode, AudioInputProcessingStatus,
    AudioTimestampSource, DeviceFormat,
};

const PCM_FLOAT: i32 = 4;
const READ_NON_BLOCKING: i32 = 1;

struct Record {
    resource: Resource,
    rate: u32,
    channels: u16,
    chunk: usize,
}

impl Record {
    fn open(env: &mut Env<'_>, options: &AudioInputOptions, rate: u32) -> Result<Self, String> {
        let preferred_channels = if options.channels >= 2 { 2 } else { 1 };
        let chunk = if options.buffer_size == 0 {
            256
        } else {
            options.buffer_size as usize
        };
        if chunk > 1_048_576 {
            return Err("Android input buffer_size must be at most 1048576 frames".into());
        }
        let requested_rate =
            i32::try_from(rate).map_err(|_| "input sample rate exceeds Android's range")?;
        let mut selected = None;
        'format: for channels in (1..=preferred_channels).rev() {
            let mask = if channels == 1 { 16 } else { 12 };
            for candidate in [requested_rate, 48_000, 44_100, 16_000] {
                let size = call(env, |env| {
                    env.call_static_method(
                        jni::jni_str!("android/media/AudioRecord"),
                        jni::jni_str!("getMinBufferSize"),
                        jni::jni_sig!("(III)I"),
                        &[
                            JValue::Int(candidate),
                            JValue::Int(mask),
                            JValue::Int(PCM_FLOAT),
                        ],
                    )?
                    .i()
                })?;
                if size > 0 {
                    selected = Some((channels, mask, candidate, size));
                    break 'format;
                }
            }
        }
        let (channels, mask, rate, minimum) =
            selected.ok_or("Android input has no supported float format")?;
        let buffer_bytes = minimum.max((chunk * usize::from(channels) * 8) as i32);
        let processed = [
            options.processing.echo_cancellation,
            options.processing.noise_suppression,
            options.processing.automatic_gain_control,
        ]
        .into_iter()
        .any(|mode| matches!(mode, Mode::Preferred | Mode::Required));
        // VoiceRecognition avoids the communication preset's automatic
        // processing; controls below still report what the device enabled.
        let source = if processed { 7 } else { 6 };
        let object = call(env, |env| {
            env.new_object(
                jni::jni_str!("android/media/AudioRecord"),
                jni::jni_sig!("(IIIII)V"),
                &[
                    JValue::Int(source),
                    JValue::Int(rate),
                    JValue::Int(mask),
                    JValue::Int(PCM_FLOAT),
                    JValue::Int(buffer_bytes),
                ],
            )
        })?;
        let resource = Resource::new(env, object)?;
        let state = call(env, |env| {
            env.call_method(
                resource.0.as_obj(),
                jni::jni_str!("getState"),
                jni::jni_sig!("()I"),
                &[],
            )?
            .i()
        })?;
        if state != 1 {
            return Err("Android input could not initialize AudioRecord".into());
        }
        Ok(Self {
            resource,
            rate: rate as u32,
            channels,
            chunk,
        })
    }

    fn start(&self, env: &mut Env<'_>) -> Result<(), String> {
        call(env, |env| {
            env.call_method(
                self.object(),
                jni::jni_str!("startRecording"),
                jni::jni_sig!("()V"),
                &[],
            )
            .map(|_| ())
        })?;
        let recording = call(env, |env| {
            env.call_method(
                self.object(),
                jni::jni_str!("getRecordingState"),
                jni::jni_sig!("()I"),
                &[],
            )?
            .i()
        })?;
        if recording != 3 {
            return Err("Android input did not start recording".into());
        }
        Ok(())
    }

    fn stop(&self, env: &mut Env<'_>) -> Result<(), String> {
        call(env, |env| {
            env.call_method(
                self.object(),
                jni::jni_str!("stop"),
                jni::jni_sig!("()V"),
                &[],
            )
            .map(|_| ())
        })
    }

    fn object(&self) -> &JObject<'_> {
        self.resource.0.as_obj()
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    rate: u32,
    stop: &AtomicBool,
    status: &Mutex<AudioInputProcessingStatus>,
    ready: &mut Option<Ready>,
) -> Result<(), String> {
    let session = clock.session.clone();
    session
        .ensure_platform()
        .map_err(|error| error.to_string())?;
    if session.suspended() {
        return Err("cannot open capture while the audio session is suspended".into());
    }
    let record = Record::open(env, options, rate)?;
    device::select(env, activity, record.object(), options.device.as_deref())?;
    let record_session = call(env, |env| {
        env.call_method(
            record.object(),
            jni::jni_str!("getAudioSessionId"),
            jni::jni_sig!("()I"),
            &[],
        )?
        .i()
    })?;
    let effects = Effects::open(env, record_session, options.processing);
    let actual = effects.status(env);
    options
        .processing
        .verify(actual)
        .map_err(|error| error.to_string())?;
    *status.lock().unwrap_or_else(PoisonError::into_inner) = actual;
    let samples = record.chunk * usize::from(record.channels);
    let array = call(env, |env| env.new_float_array(samples))?;
    let timestamp = call(env, |env| {
        env.new_object(
            jni::jni_str!("android/media/AudioTimestamp"),
            jni::jni_sig!("()V"),
            &[],
        )
    })?;
    let mut block = vec![0.0; samples];
    let capacity = (u64::from(options.latency_ms) * u64::from(record.rate) / 1000).max(1) as usize;
    let (mut writer, reader) =
        capture_ring(capacity, usize::from(record.channels), record.rate, clock);
    let mut epoch = session.capture_epoch();
    if session.suspended() {
        return Err("audio session was interrupted while opening capture".into());
    }
    record.start(env)?;
    let identity = device::identity(env, record.object())?;
    let route = identity.as_ref().map(|(id, _)| *id);
    let format = DeviceFormat {
        id: cpal::DeviceId::new(cpal::HostId::AAudio, route.unwrap_or(-1).to_string()).to_string(),
        name: identity.map_or_else(|| "Default Android input".into(), |(_, name)| name),
        channels: record.channels,
        sample_rate: record.rate,
    };
    if let Some(requested) = options.device.as_deref() {
        if requested != "aaudio:-1" && requested != format.id {
            return Err(format!("Android did not route capture to {requested:?}"));
        }
    }
    if ready
        .take()
        .expect("one ready notification")
        .send(Ok((reader, format)))
        .is_err()
    {
        return Ok(());
    }
    let mut frames = 0_u64;
    let mut running = true;
    let mut next_check = Instant::now();
    let outcome = (|| {
        while !stop.load(Ordering::Acquire) {
            if session.suspended() {
                if running {
                    record.stop(env)?;
                    running = false;
                }
                std::thread::park_timeout(Duration::from_millis(10));
                continue;
            }
            let current_epoch = session.capture_epoch();
            if !running || current_epoch != epoch {
                // Even a loss/gain pair between reads must discard buffered
                // hardware PCM. AudioRecord restarts its timestamp frame count.
                if running {
                    record.stop(env)?;
                }
                record.start(env)?;
                frames = 0;
                epoch = current_epoch;
                running = true;
                writer.shared().report_discontinuity(false);
                next_check = Instant::now();
            }
            if Instant::now() >= next_check {
                let actual = effects.status(env);
                *status.lock().unwrap_or_else(PoisonError::into_inner) = actual;
                options
                    .processing
                    .verify(actual)
                    .map_err(|error| error.to_string())?;
                if route.is_some() && device::routed_id(env, record.object())? != route {
                    return Err("Android input route changed".into());
                }
                next_check = Instant::now() + Duration::from_millis(100);
            }
            let count = call(env, |env| {
                env.call_method(
                    record.object(),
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
            if count < 0 {
                return Err(format!("Android AudioRecord read failed ({count})"));
            }
            if count == 0 {
                std::thread::park_timeout(Duration::from_millis(1));
                continue;
            }
            let count = count as usize;
            if count > samples || !count.is_multiple_of(usize::from(record.channels)) {
                return Err("Android AudioRecord returned an invalid sample count".into());
            }
            call(env, |env| array.get_region(env, 0, &mut block[..count]))?;
            let block_frames = count / usize::from(record.channels);
            let time = capture_time(
                env,
                record.object(),
                &timestamp,
                frames,
                block_frames,
                record.rate,
            )?;
            if session.suspended() || session.capture_epoch() != epoch {
                continue;
            }
            writer.write_at(&block[..count], time);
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
