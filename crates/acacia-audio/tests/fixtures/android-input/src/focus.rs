use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioClock, AudioInput, AudioInputOptions, AudioInputSession, AudioSessionState, DspClock,
};
use jni::objects::JValue;
use jni::Env;

fn change(env: &mut Env<'_>, code: i32, previous: bool) -> Result<(), String> {
    env.call_static_method(
        jni::jni_str!("com/acacia/audio/input/ProbeActivity"),
        jni::jni_str!("changeFocus"),
        jni::jni_sig!("(IZ)V"),
        &[JValue::Int(code), JValue::Bool(previous)],
    )
    .map(|_| ())
    .map_err(|error| {
        env.exception_clear();
        error.to_string()
    })
}

pub(super) fn released(env: &mut Env<'_>) -> Result<(), String> {
    env.call_static_method(
        jni::jni_str!("com/acacia/audio/input/ProbeActivity"),
        jni::jni_str!("requireFocusReleased"),
        jni::jni_sig!("()V"),
        &[],
    )
    .map(|_| ())
    .map_err(|error| {
        env.exception_clear();
        error.to_string()
    })
}

fn state(clock: &AudioClock, expected: AudioSessionState) -> Result<(), String> {
    let actual = clock.0.session_state();
    if actual != expected {
        return Err(format!("focus state {actual:?}, expected {expected:?}"));
    }
    Ok(())
}

fn wait_state(clock: &AudioClock, expected: AudioSessionState) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while clock.0.session_state() != expected && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    state(clock, expected)
}

fn compete(env: &mut Env<'_>, acquire: bool) -> Result<(), String> {
    env.call_static_method(
        jni::jni_str!("com/acacia/audio/input/ProbeActivity"),
        jni::jni_str!("competeForFocus"),
        jni::jni_sig!("(Z)V"),
        &[JValue::Bool(acquire)],
    )
    .map(|_| ())
    .map_err(|error| {
        env.exception_clear();
        error.to_string()
    })
}

fn drain(session: &mut AudioInputSession) -> Result<(), String> {
    let mut buffer = [0.0; 512];
    while session
        .read(&mut buffer)
        .map_err(|error| error.to_string())?
        .frames
        != 0
    {}
    Ok(())
}

fn discontinuity(session: &mut AudioInputSession) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut buffer = [0.0; 512];
    while Instant::now() < deadline {
        let read = session
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if read.frames != 0 && read.discontinuous {
            return Ok(());
        }
        if let Some(error) = session.error() {
            return Err(error);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Err("resumed capture lacked a discontinuity".into())
}

pub(super) fn check(
    env: &mut Env<'_>,
    clock: &AudioClock,
    input: &mut AudioInput,
    capture: &mut AudioInputSession,
) -> Result<(), String> {
    use AudioSessionState::{Active, Interrupted, ResumeRequired};
    let other_clock = AudioClock(Arc::new(DspClock::new(48_000)));
    let mut other = input
        .open(
            &AudioInputOptions::default(),
            &other_clock,
            &acacia_audio::AudioMemory::default(),
        )
        .map_err(|e| e.to_string())?;
    super::read_audio(&mut other)?;
    compete(env, true)?;
    let delivered = wait_state(clock, Interrupted);
    let released = compete(env, false);
    delivered?;
    released?;
    wait_state(clock, Active)?;
    wait_state(&other_clock, Active)?;
    discontinuity(capture)?;
    discontinuity(&mut other)?;
    change(env, -2, false)?;
    state(clock, Interrupted)?;
    state(&other_clock, Interrupted)?;
    if clock.0.resume_session().is_ok() {
        return Err("resumed during transient focus loss".into());
    }
    let before = clock.0.current_samples();
    clock.0.advance(128);
    if clock.0.current_samples() != before {
        return Err("clock advanced during focus loss".into());
    }
    std::thread::sleep(Duration::from_millis(60));
    drain(capture)?;
    let position = capture.position();
    std::thread::sleep(Duration::from_millis(60));
    if capture.position() != position {
        return Err("capture continued during focus loss".into());
    }
    clock.0.set_paused(true);
    change(env, 1, false)?;
    state(clock, Active)?;
    if !clock.0.is_paused() {
        return Err("focus gain cleared manual pause".into());
    }
    discontinuity(capture)?;
    discontinuity(&mut other)?;
    clock.0.set_paused(false);
    drop(other);
    drop(other_clock);
    super::read_audio(capture)?;

    change(env, -1, false)?;
    state(clock, ResumeRequired)?;
    change(env, 1, true)?;
    state(clock, ResumeRequired)?;
    clock
        .0
        .resume_session()
        .map_err(|error| error.to_string())?;
    state(clock, Active)?;
    change(env, -2, true)?;
    state(clock, Active)?;
    discontinuity(capture)?;

    drain(capture)?;
    change(env, -3, false)?;
    state(clock, Interrupted)?;
    change(env, 1, false)?;
    state(clock, Active)?;
    discontinuity(capture)?;
    super::read_audio(capture)?;
    Ok(())
}
