#![cfg(target_os = "android")]

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioClock, AudioInput, AudioInputOptions, AudioInputPermission,
    AudioInputProcessingMode as Mode, AudioInputProcessingOptions,
    AudioInputProcessingState as State, AudioInputSession, DspClock,
};
use jni::objects::{Global, JClass, JObject, JString};
use jni::{errors::ThrowRuntimeExAndDefault, EnvUnowned};

mod defaults;
mod devices;
mod focus;
mod midi;

static APPLICATION: OnceLock<Global<JObject<'static>>> = OnceLock::new();

#[no_mangle]
pub extern "system" fn Java_com_acacia_audio_input_ProbeActivity_runChecks<'local>(
    mut unowned: EnvUnowned<'local>,
    _class: JClass<'local>,
    activity: JObject<'local>,
    mode: jni::sys::jint,
) -> JString<'local> {
    unowned
        .with_env(|env| -> jni::errors::Result<_> {
            let activity = env.new_global_ref(activity)?;
            let vm = env.get_java_vm()?;
            let application = env
                .call_method(
                    &activity,
                    jni::jni_str!("getApplicationContext"),
                    jni::jni_sig!("()Landroid/content/Context;"),
                    &[],
                )?
                .l()?;
            let application = env.new_global_ref(application)?;
            APPLICATION.get_or_init(|| {
                // SAFETY: CPAL uses the process-lifetime application reference.
                // This fixture has no NativeActivity to install it automatically.
                unsafe {
                    ndk_context::initialize_android_context(
                        vm.get_raw().cast(),
                        application.as_raw().cast(),
                    )
                };
                application
            });
            // SAFETY: the global activity reference and VM outlive every session
            // in check(); all capture workers have joined before they are cleared.
            unsafe {
                acacia_audio::set_android_activity(vm.get_raw().cast(), activity.as_raw().cast());
            }
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match mode {
                0 => check(env, false),
                4 => check(env, true),
                1 => devices::check(env),
                2 => defaults::check(env),
                3 => midi::check(env),
                _ => Err("unknown acceptance mode".into()),
            }));
            // SAFETY: null pointers clear the registration; every session in
            // check() has stopped and its capture workers have joined.
            unsafe {
                acacia_audio::set_android_activity(std::ptr::null_mut(), std::ptr::null_mut());
            }
            let report = match outcome {
                Ok(Ok(report)) => format!("PASS {report}"),
                Ok(Err(error)) => format!("FAIL {error}"),
                Err(_) => "FAIL native panic".into(),
            };
            env.new_string(report)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

fn read_audio(session: &mut AudioInputSession) -> Result<u64, String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut buffer = [0.0_f32; 512];
    let mut frames = 0_u64;
    let mut last = None;
    while frames < 2048 && Instant::now() < deadline {
        let read = session
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if read.frames != 0 {
            if last.is_some_and(|previous| read.host_time_nanos < previous) {
                return Err("capture timestamps moved backwards".into());
            }
            last = Some(read.host_time_nanos);
            frames += read.frames as u64;
        } else {
            if let Some(error) = session.error() {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    if frames < 2048 {
        return Err(format!("capture stalled at {frames} frames"));
    }
    Ok(frames)
}

fn check(env: &mut jni::Env<'_>, timed: bool) -> Result<String, String> {
    let mut input = AudioInput::new();
    if input.permission() != AudioInputPermission::Granted {
        return Err("permission not granted".into());
    }
    let clock = AudioClock(Arc::new(DspClock::new(48_000)));
    let capabilities = AudioInput::processing_capabilities().map_err(|error| error.to_string())?;
    let mut first = input
        .open(
            &AudioInputOptions::default(),
            &clock,
            &acacia_audio::AudioMemory::default(),
        )
        .map_err(|error| error.to_string())?;
    let first_frames = read_audio(&mut first)?;
    focus::check(env, &clock, &mut input, &mut first)?;
    let invalid_device = AudioInputOptions {
        device: Some("aaudio:2147483647".into()),
        ..Default::default()
    };
    if input
        .open(
            &invalid_device,
            &clock,
            &acacia_audio::AudioMemory::default(),
        )
        .is_ok()
    {
        return Err("missing device unexpectedly opened".into());
    }
    read_audio(&mut first)?;
    let mut second = input
        .open(
            &AudioInputOptions::default(),
            &clock,
            &acacia_audio::AudioMemory::default(),
        )
        .map_err(|error| error.to_string())?;
    read_audio(&mut second)?;
    let closing = timed.then(Instant::now);
    drop(first);
    let close_nanos = closing.map(|closing| closing.elapsed().as_nanos());
    read_audio(&mut second)?;
    drop(second);
    let mut report = format!(
        "frames={first_frames}; independent sessions and release; capabilities={capabilities:?}"
    );
    let mut confirmed_controls = 0;
    let mut rejected_controls = 0;
    for index in 0..3 {
        let supported = [
            capabilities.echo_cancellation,
            capabilities.noise_suppression,
            capabilities.automatic_gain_control,
        ][index];
        for (mode, expected) in [
            (Mode::Required, State::Enabled),
            (Mode::RequireDisabled, State::Disabled),
        ] {
            let mut processing = AudioInputProcessingOptions::default();
            match index {
                0 => processing.echo_cancellation = mode,
                1 => processing.noise_suppression = mode,
                _ => processing.automatic_gain_control = mode,
            }
            let options = AudioInputOptions {
                processing,
                ..Default::default()
            };
            let opened = input.open(&options, &clock, &acacia_audio::AudioMemory::default());
            if !supported {
                if opened.is_ok() {
                    return Err("unsupported required processing opened a recorder".into());
                }
                rejected_controls += 1;
                continue;
            }
            let mut capture = opened.map_err(|error| error.to_string())?;
            read_audio(&mut capture)?;
            let actual = capture
                .processing_status()
                .ok_or("processing status missing")?;
            if [
                actual.echo_cancellation,
                actual.noise_suppression,
                actual.automatic_gain_control,
            ][index]
                != expected
            {
                return Err(format!("processing state mismatch: {actual:?}"));
            }
            confirmed_controls += 1;
        }
    }
    let options = AudioInputOptions {
        processing: AudioInputProcessingOptions {
            echo_cancellation: Mode::Preferred,
            noise_suppression: Mode::Preferred,
            automatic_gain_control: Mode::Preferred,
        },
        sample_rate: Some(44_100),
        channels: 2,
        ..Default::default()
    };
    let mut preferred = input
        .open(&options, &clock, &acacia_audio::AudioMemory::default())
        .map_err(|error| error.to_string())?;
    read_audio(&mut preferred)?;
    let format = preferred.format().ok_or("missing capture format")?;
    if format.sample_rate != 44_100 || format.channels != 2 {
        return Err("requested stereo format was lost".into());
    }
    drop(preferred);
    for _ in 0..8 {
        let mut session = input
            .open(
                &AudioInputOptions::default(),
                &clock,
                &acacia_audio::AudioMemory::default(),
            )
            .map_err(|error| error.to_string())?;
        read_audio(&mut session)?;
    }
    report.push_str(&format!("; confirmed controls={confirmed_controls}; rejected unsupported={rejected_controls}; stereo, preferred processing, and repeated release passed"));
    drop(clock);
    focus::released(env)?;
    report.push_str(
        "; Android-managed focus competition, injected losses, resume, discontinuities, stale callbacks, and shared ownership passed",
    );
    if let Some(close_nanos) = close_nanos {
        report.push('\n');
        report.push_str(&format!(
            r#"ACACIA_BENCH {{"case":"audio.android.input-close","metric":"nanoseconds","value":{close_nanos}}}"#
        ));
    }
    Ok(report)
}
