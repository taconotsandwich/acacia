use super::*;
use crate::midi::MidiDirection;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_io::android::{call, load_class, with_activity};
use jni::objects::{JObjectArray, JString, JValue};

#[cfg(feature = "test-support")]
pub mod connection;

#[cfg(not(feature = "test-support"))]
mod connection;

#[cfg(feature = "test-support")]
pub mod receiver;

#[cfg(not(feature = "test-support"))]
mod receiver;
use connection::Connection;

const CLASS: &str = "com.acacia.audio.MidiConnection";

fn error(value: impl std::fmt::Display) -> AudioError {
    AudioError::Device(format!("MIDI: {value}"))
}

pub(crate) fn access_status() -> MidiAccessStatus {
    let available = with_activity(|env, activity| {
        Ok(call(env, |env| {
            let class = load_class(env, activity, CLASS)?;
            env.call_static_method(
                class,
                jni::jni_str!("supported"),
                jni::jni_sig!("(Landroid/content/Context;)Z"),
                &[activity.into()],
            )?
            .z()
        }))
    })
    .and_then(std::convert::identity);
    match available {
        Ok(supported) => MidiAccessStatus {
            state: if supported {
                MidiAccessState::Granted
            } else {
                MidiAccessState::Unsupported
            },
            sysex_enabled: supported,
            last_error: None,
        },
        Err(error) => MidiAccessStatus {
            state: MidiAccessState::Failed,
            sysex_enabled: false,
            last_error: Some(error),
        },
    }
}

pub(crate) fn request_access(_: bool) -> Result<(), AudioError> {
    let status = access_status();
    if status.state == MidiAccessState::Granted {
        Ok(())
    } else {
        Err(error(
            status
                .last_error
                .unwrap_or_else(|| "Android MIDI unavailable".into()),
        ))
    }
}

fn ports(input: bool) -> Result<Vec<MidiPortInfo>, AudioError> {
    with_activity(|env, activity| {
        Ok(call(env, |env| {
            let class = load_class(env, activity, CLASS)?;
            let value = env
                .call_static_method(
                    class,
                    jni::jni_str!("ports"),
                    jni::jni_sig!("(Landroid/content/Context;Z)[Ljava/lang/String;"),
                    &[activity.into(), JValue::Bool(input)],
                )?
                .l()?;
            let values = JObjectArray::<JString>::cast_local(env, value)?;
            let mut ports = Vec::new();
            for index in (0..values.len(env)?).step_by(2) {
                let info = env.with_local_frame(4, |env| -> jni::errors::Result<_> {
                    let id = values
                        .get_element(env, index)?
                        .mutf8_chars(env)?
                        .to_str()
                        .into_owned();
                    let name = values
                        .get_element(env, index + 1)?
                        .mutf8_chars(env)?
                        .to_str()
                        .into_owned();
                    Ok(MidiPortInfo {
                        id,
                        name,
                        direction: if input {
                            MidiDirection::Input
                        } else {
                            MidiDirection::Output
                        },
                    })
                })?;
                ports.push(info);
            }
            Ok(ports)
        }))
    })
    .and_then(std::convert::identity)
    .map_err(error)
}

pub(crate) fn inputs() -> Result<Vec<MidiPortInfo>, AudioError> {
    ports(true)
}
pub(crate) fn outputs() -> Result<Vec<MidiPortInfo>, AudioError> {
    ports(false)
}

fn select(id: &str, input: bool) -> Result<(MidiPortInfo, i32, i32), AudioError> {
    let info = ports(input)?
        .into_iter()
        .find(|port| port.id == id)
        .ok_or_else(|| AudioError::DeviceLost(format!("MIDI port {id}")))?;
    let (device, port) = id
        .split_once(':')
        .ok_or_else(|| error("invalid MIDI port identity"))?;
    Ok((
        info,
        device.parse().map_err(error)?,
        port.parse().map_err(error)?,
    ))
}

pub(crate) struct Input(Connection);
impl Input {
    pub fn close(self) {}
    pub fn ready(&self) -> Result<bool, AudioError> {
        self.0.ready()
    }
}

pub(crate) fn open_input(
    memory: &AudioMemory,
    id: &str,
    producer: Producer,
) -> Result<(MidiPortInfo, Input), AudioError> {
    let receiver = receiver::Registration::new(memory, producer)?;
    let (info, device, port) = select(id, true)?;
    Ok((
        info,
        Input(Connection::open(memory, device, port, Some(receiver))?),
    ))
}

impl Output for Connection {
    fn ready(&self) -> Result<bool, AudioError> {
        Connection::ready(self)
    }
    fn send(&mut self, bytes: &[u8]) -> Result<(), AudioError> {
        Connection::send(self, bytes)
    }
}

pub(crate) fn open_output(
    memory: &AudioMemory,
    id: &str,
) -> Result<(MidiPortInfo, OutputSink), AudioError> {
    let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Connection>() as u64)?;
    let (info, device, port) = select(id, false)?;
    let mut connection = Connection::open(memory, device, port, None)?;
    connection.storage = storage;
    Ok((info, Box::new(connection)))
}
