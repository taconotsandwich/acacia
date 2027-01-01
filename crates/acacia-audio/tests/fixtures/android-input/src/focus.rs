use acacia_audio::engine::AudioClockInternal as _;
use std::sync::Arc;
use std::time::Duration;

use acacia_audio::{
    AudioClock, AudioInput, AudioInputOptions, AudioInputSession, AudioSessionState, DspClock,
};
use jni::Env;
use jni::objects::JValue;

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
    let actual = clock.dsp().session_state();
    if actual != expected {
        return Err(format!("focus state {actual:?}, expected {expected:?}"));
    }
    Ok(())
}

fn wait_state(clock: &AudioClock, expected: AudioSessionState) -> Result<(), String> {
    crate::wait::wait_until("focus state did not arrive", None, || {
        (clock.dsp().session_state() == expected).then_some(())
    })?;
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
    let mut buffer = [0.0; 512];
    crate::wait::wait_until("resumed capture lacked a discontinuity", None, || {
        let read = match session.read(&mut buffer) {
            Ok(read) => read,
            Err(error) => return Some(Err(error.to_string())),
        };
        if read.frames != 0 && read.discontinuous {
            return Some(Ok(()));
        }
        session.error().map(Err)
    })?
}

pub(super) fn check(
    env: &mut Env<'_>,
    clock: &AudioClock,
    input: &mut AudioInput,
    capture: &mut AudioInputSession,
) -> Result<(), String> {
    use AudioSessionState::{Active, Interrupted, ResumeRequired};
    let other_clock = AudioClock::from_dsp(Arc::new(DspClock::new(48_000)));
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
    if clock.dsp().resume_session().is_ok() {
        return Err("resumed during transient focus loss".into());
    }
    let before = clock.dsp().current_samples();
    clock.dsp().advance(128);
    if clock.dsp().current_samples() != before {
        return Err("clock advanced during focus loss".into());
    }
    crate::wait::wait_until("capture did not suspend after focus loss", None, || {
        (capture.is_suspended()).then_some(())
    })?;
    drain(capture)?;
    let position = capture.position();
    std::thread::sleep(Duration::from_millis(60));
    if capture.position() != position {
        return Err("capture continued during focus loss".into());
    }
    clock.dsp().set_paused(true);
    change(env, 1, false)?;
    state(clock, Active)?;
    if !clock.dsp().is_paused() {
        return Err("focus gain cleared manual pause".into());
    }
    discontinuity(capture)?;
    discontinuity(&mut other)?;
    clock.dsp().set_paused(false);
    drop(other);
    drop(other_clock);
    super::read_audio(capture)?;

    change(env, -1, false)?;
    state(clock, ResumeRequired)?;
    change(env, 1, true)?;
    state(clock, ResumeRequired)?;
    clock
        .dsp()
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
