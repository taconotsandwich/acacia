use std::str::FromStr;

use jni::Env;
use jni::objects::{JObject, JObjectArray, JString, JValue};

use super::java::call;

pub(super) fn select(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    record: &JObject<'_>,
    requested: Option<&str>,
) -> Result<(), String> {
    let Some(requested) = requested else {
        return Ok(());
    };
    let id = cpal::DeviceId::from_str(requested).map_err(|error| error.to_string())?;
    if id.host() != cpal::HostId::AAudio {
        return Err("input device does not belong to Android audio".into());
    }
    let id: i32 = id
        .id()
        .parse()
        .map_err(|_| "invalid Android input device id")?;
    if id == -1 {
        return Ok(());
    }
    let devices = call(env, |env| {
        let service = env.new_string("audio")?;
        let manager = env
            .call_method(
                activity,
                jni::jni_str!("getSystemService"),
                jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[(&service).into()],
            )?
            .l()?;
        let devices = env
            .call_method(
                manager,
                jni::jni_str!("getDevices"),
                jni::jni_sig!("(I)[Landroid/media/AudioDeviceInfo;"),
                &[JValue::Int(1)],
            )?
            .l()?;
        JObjectArray::<JObject<'_>>::cast_local(env, devices)
    })?;
    let count = call(env, |env| devices.len(env))?;
    for index in 0..count {
        let device: JObject<'_> = call(env, |env| devices.get_element(env, index))?;
        let candidate = call(env, |env| {
            env.call_method(&device, jni::jni_str!("getId"), jni::jni_sig!("()I"), &[])?
                .i()
        })?;
        if candidate == id {
            let accepted = call(env, |env| {
                env.call_method(
                    record,
                    jni::jni_str!("setPreferredDevice"),
                    jni::jni_sig!("(Landroid/media/AudioDeviceInfo;)Z"),
                    &[(&device).into()],
                )?
                .z()
            })?;
            return if accepted {
                Ok(())
            } else {
                Err(format!("input device {requested:?} refused routing"))
            };
        }
    }
    Err(format!("input device {requested:?} is not present"))
}

pub(super) fn identity(
    env: &mut Env<'_>,
    record: &JObject<'_>,
) -> Result<Option<(i32, String)>, String> {
    call(env, |env| {
        env.with_local_frame(8, |env| Ok(identity_inner(env, record)))
    })?
}

fn identity_inner(
    env: &mut Env<'_>,
    record: &JObject<'_>,
) -> Result<Option<(i32, String)>, String> {
    call(env, |env| {
        let device = env
            .call_method(
                record,
                jni::jni_str!("getRoutedDevice"),
                jni::jni_sig!("()Landroid/media/AudioDeviceInfo;"),
                &[],
            )?
            .l()?;
        if device.is_null() {
            return Ok(None);
        }
        let id = env
            .call_method(&device, jni::jni_str!("getId"), jni::jni_sig!("()I"), &[])?
            .i()?;
        let name = env
            .call_method(
                &device,
                jni::jni_str!("getProductName"),
                jni::jni_sig!("()Ljava/lang/CharSequence;"),
                &[],
            )?
            .l()?;
        let name = env
            .call_method(
                name,
                jni::jni_str!("toString"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        Ok(Some((
            id,
            JString::cast_local(env, name)?
                .mutf8_chars(env)?
                .to_str()
                .into_owned(),
        )))
    })
}

pub(super) fn routed_id(env: &mut Env<'_>, record: &JObject<'_>) -> Result<Option<i32>, String> {
    call(env, |env| {
        env.with_local_frame(8, |env| {
            let device = env
                .call_method(
                    record,
                    jni::jni_str!("getRoutedDevice"),
                    jni::jni_sig!("()Landroid/media/AudioDeviceInfo;"),
                    &[],
                )?
                .l()?;
            if device.is_null() {
                return Ok(None);
            }
            Ok(Some(
                env.call_method(device, jni::jni_str!("getId"), jni::jni_sig!("()I"), &[])?
                    .i()?,
            ))
        })
    })
}
