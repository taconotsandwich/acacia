use acacia_audio::engine::AudioClockInternal as _;
use acacia_app::App;
use acacia_audio::{
    AudioClock, AudioPlugin, Audio, engine::AudioState, MidiAccessState, MidiDevices, MidiInput, MidiInputOptions,
    MidiMessage, MidiOutput, MidiQueueOptions,
};
use acacia_loader::plugin::AssetLoaderPlugin;
use jni::{Env, objects::JValue};
use std::time::Duration;

fn error(value: impl std::fmt::Display) -> String {
    value.to_string()
}
fn require(value: bool, reason: &str) -> Result<(), String> {
    if value { Ok(()) } else { Err(reason.into()) }
}
fn until(mut ready: impl FnMut() -> Result<bool, String>) -> Result<(), String> {
    crate::wait::wait_until(
        "MIDI acceptance condition timed out",
        None,
        || match ready() {
            Ok(false) => None,
            other => Some(other.map(|_| ())),
        },
    )?
}

fn enabled(env: &mut Env<'_>, value: bool) -> Result<(), String> {
    env.call_static_method(
        jni::jni_str!("com/acacia/audio/input/MidiProbeDevice"),
        jni::jni_str!("enabled"),
        jni::jni_sig!("(Landroid/content/Context;Z)V"),
        &[
            super::APPLICATION
                .get()
                .ok_or("no application")?
                .as_obj()
                .into(),
            JValue::Bool(value),
        ],
    )
    .map(|_| ())
    .map_err(error)
}
fn hold(env: &mut Env<'_>, value: bool) -> Result<(), String> {
    env.call_static_method(
        jni::jni_str!("com/acacia/audio/input/MidiProbeDevice"),
        jni::jni_str!("holdCallbacks"),
        jni::jni_sig!("(Z)V"),
        &[JValue::Bool(value)],
    )
    .map(|_| ())
    .map_err(error)
}
fn open_ports(env: &mut Env<'_>) -> Result<i32, String> {
    env.call_static_method(
        jni::jni_str!("com/acacia/audio/input/MidiProbeDevice"),
        jni::jni_str!("openPorts"),
        jni::jni_sig!("()I"),
        &[],
    )
    .and_then(|value| value.i())
    .map_err(error)
}

fn input_id() -> Result<Option<String>, String> {
    Ok(MidiDevices::inputs()
        .map_err(error)?
        .into_iter()
        .find(|port| port.name.contains("Acacia MIDI Loopback"))
        .map(|port| port.id))
}

fn device_owners(env: &mut Env<'_>) -> Result<i32, String> {
    env.call_static_method(
        jni::jni_str!("com/acacia/audio/input/MidiProbeDevice"),
        jni::jni_str!("deviceOwners"),
        jni::jni_sig!("()I"),
        &[],
    )
    .and_then(|value| value.i())
    .map_err(error)
}

fn ready_input(input: &MidiInput) -> Result<(), String> {
    until(|| {
        let status = input.status();
        if let Some(error) = status.last_error {
            return Err(error);
        }
        Ok(status.connected)
    })
}
fn ready_output(output: &MidiOutput) -> Result<(), String> {
    until(|| {
        let status = output.status();
        if let Some(error) = status.last_error {
            return Err(error);
        }
        Ok(status.connected)
    })
}
fn message(input: &mut MidiInput, expected: &[u8]) -> Result<(), String> {
    until(|| Ok(input.next_message_bytes() > 0))?;
    let event = input.poll().ok_or("MIDI message disappeared")?;
    require(
        event.message.bytes() == expected,
        "MIDI message mismatch",
    )?;
    require(
        event.info.timestamp_micros > 0,
        "Android input timestamp missing",
    )
}

pub(super) fn check(env: &mut Env<'_>) -> Result<String, String> {
    enabled(env, true)?;
    let outcome = checks(env);
    let release = hold(env, false);
    let restore = enabled(env, true);
    outcome.and(release).and(restore)?;
    Ok("Android MIDI: real service loopback, SysEx fragmentation, clock pause/cancel, independent inputs, exclusive output, bounded overflow, early close, device removal, and runtime retirement".into())
}

fn checks(env: &mut Env<'_>) -> Result<(), String> {
    require(
        MidiDevices::access_status().state == MidiAccessState::Granted,
        "Android MIDI unavailable",
    )?;
    MidiDevices::request_access(true).map_err(error)?;
    until(|| Ok(input_id()?.is_some()))?;
    let input_id = input_id()?.ok_or("loopback input missing")?;
    let output_id = MidiDevices::outputs()
        .map_err(error)?
        .into_iter()
        .find(|port| port.name.contains("Acacia MIDI Loopback"))
        .ok_or("loopback output missing")?
        .id;
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin)
        .add_plugin(AudioPlugin::without_output());
    let clock = app.world.resource::<AudioClock>().dsp().clone();
    clock.advance(100);
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let options = MidiInputOptions {
        capacity: 2,
        max_message_bytes: 8192,
    };
    require(
        MidiInput::open(&*state, "missing", options).is_err(),
        "missing MIDI port opened",
    )?;
    let mut first = MidiInput::open(&*state, &input_id, options).map_err(error)?;
    let mut second = MidiInput::open(&*state, &input_id, options).map_err(error)?;
    ready_input(&first)?;
    ready_input(&second)?;
    let mut output =
        MidiOutput::open(&*state, &output_id, MidiQueueOptions::default()).map_err(error)?;
    ready_output(&output)?;
    until(|| Ok(open_ports(env)? == 3))?;
    let duplicate =
        MidiOutput::open(&*state, &output_id, MidiQueueOptions::default()).map_err(error)?;
    until(|| Ok(duplicate.status().closed))?;
    require(
        duplicate.status().last_error.is_some(),
        "exclusive MIDI output lacked error",
    )?;
    drop(duplicate);

    let note = [0x90, 60, 100];
    clock.set_paused(true);
    let cancelled = output
        .schedule(100, MidiMessage::new(&[0x90, 1, 100]).map_err(error)?)
        .map_err(error)?;
    output
        .schedule(100, MidiMessage::new(&note).map_err(error)?)
        .map_err(error)?;
    require(output.cancel(cancelled), "MIDI cancel failed")?;
    std::thread::sleep(Duration::from_millis(30));
    require(
        output.status().sent == 0 && first.status().buffered == 0,
        "paused MIDI output sent early",
    )?;
    clock.set_paused(false);
    message(&mut first, &note)?;
    message(&mut second, &note)?;
    require(output.status().sent == 1, "MIDI output count mismatch")?;
    first.close();
    until(|| Ok(open_ports(env)? == 2))?;
    let mut sysex = vec![0x55; 4096];
    sysex[0] = 0xf0;
    sysex[4095] = 0xf7;
    output
        .send(MidiMessage::new(&sysex).map_err(error)?)
        .map_err(error)?;
    message(&mut second, &sysex)?;
    require(
        first.poll().is_none(),
        "closed input received a later message",
    )?;
    let before = second.status().decoder.messages;
    for key in 1..=4 {
        output
            .send(MidiMessage::new(&[0x90, key, 100]).map_err(error)?)
            .map_err(error)?;
    }
    until(|| Ok(second.status().decoder.messages >= before + 4))?;
    require(
        second.status().dropped == 2,
        "bounded MIDI overflow count mismatch",
    )?;
    message(&mut second, &[0x90, 1, 100])?;
    message(&mut second, &[0x90, 2, 100])?;

    second.close();
    output.close();
    until(|| Ok(open_ports(env)? == 0 && device_owners(env)? == 0))?;
    hold(env, true)?;
    for _ in 0..4 {
        let mut pending = MidiInput::open(&*state, &input_id, options).map_err(error)?;
        require(
            !pending.status().connected,
            "MIDI open callback bypassed the delivery gate",
        )?;
        pending.close();
    }
    hold(env, false)?;
    until(|| Ok(open_ports(env)? == 0 && device_owners(env)? == 0))?;
    second = MidiInput::open(&*state, &input_id, options).map_err(error)?;
    output = MidiOutput::open(&*state, &output_id, MidiQueueOptions::default()).map_err(error)?;
    ready_input(&second)?;
    ready_output(&output)?;
    output
        .send(MidiMessage::new(&[0xf8]).map_err(error)?)
        .map_err(error)?;
    message(&mut second, &[0xf8])?;

    enabled(env, false)?;
    until(|| Ok(second.status().closed && output.status().closed))?;
    require(
        second.status().last_error.is_some() && output.status().last_error.is_some(),
        "device removal lost its error",
    )?;
    require(
        output
            .send(MidiMessage::new(&[0xf8]).map_err(error)?)
            .is_err(),
        "disconnected output accepted a message",
    )?;
    second.close();
    output.close();
    enabled(env, true)?;
    until(|| Ok(self::input_id()?.is_some()))?;
    let fresh_id = self::input_id()?.ok_or("reconnected input missing")?;
    let mut fresh = MidiInput::open(&*state, &fresh_id, options).map_err(error)?;
    ready_input(&fresh)?;
    require(state.request_stop_all(), "runtime retirement failed")?;
    require(
        !fresh.status().runtime_active,
        "retired MIDI input still active",
    )?;
    require(
        MidiInput::open(&*state, &fresh_id, options).is_err(),
        "retired runtime opened MIDI",
    )?;
    fresh.close();
    until(|| Ok(open_ports(env)? == 0 && device_owners(env)? == 0))?;
    Ok(())
}
