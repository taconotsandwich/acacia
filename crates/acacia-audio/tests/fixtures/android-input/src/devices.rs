use std::time::{Duration, Instant};

use acacia_audio::{AudioDeviceInfo, AudioDevices};

fn log(env: &mut jni::Env<'_>, message: &str) -> Result<(), String> {
    let result = (|| -> jni::errors::Result<()> {
        let tag = env.new_string("AcaciaDeviceChecks")?;
        let message = env.new_string(message)?;
        env.call_static_method(
            jni::jni_str!("android/util/Log"),
            jni::jni_str!("i"),
            jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;)I"),
            &[(&tag).into(), (&message).into()],
        )?;
        Ok(())
    })();
    result.map_err(|error| error.to_string())
}

fn wait_for(mut condition: impl FnMut() -> bool) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition() {
        if Instant::now() >= deadline {
            return Err("device notification did not arrive before polling".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn contains(devices: &[AudioDeviceInfo], candidate: &AudioDeviceInfo) -> bool {
    devices
        .iter()
        .any(|device| device.kind == candidate.kind && device.id == candidate.id)
}

pub(super) fn check(env: &mut jni::Env<'_>) -> Result<String, String> {
    let mut devices = AudioDevices::new();
    devices
        .watch(Duration::from_secs(120))
        .map_err(|error| error.to_string())?;
    wait_for(|| !devices.list().is_empty())?;
    let previous = devices.list();
    log(env, &format!("READY {previous:?}"))?;
    wait_for(|| {
        devices
            .list()
            .iter()
            .any(|device| !contains(&previous, device))
    })?;
    let added: Vec<_> = devices
        .list()
        .into_iter()
        .filter(|device| !contains(&previous, device))
        .collect();
    log(env, &format!("ADDED {added:?}"))?;
    wait_for(|| {
        added
            .iter()
            .all(|device| !contains(&devices.list(), device))
    })?;
    log(env, "REMOVED")?;
    devices.unwatch();
    for _ in 0..16 {
        devices
            .watch(Duration::from_secs(120))
            .map_err(|error| error.to_string())?;
        devices.unwatch();
    }
    let mut detached = AudioDevices::new();
    detached
        .watch(Duration::from_secs(120))
        .map_err(|error| error.to_string())?;
    wait_for(|| !detached.list().is_empty())?;
    // SAFETY: the fixture clears the activity only after other captures have
    // stopped. Notification cleanup owns its VM independently of this pointer.
    unsafe { acacia_audio::set_android_activity(std::ptr::null_mut(), std::ptr::null_mut()) };
    detached.unwatch();
    if detached.is_watching() {
        return Err("device watcher survived unwatch".into());
    }
    Ok("Android device addition/removal before 120-second polling, repeated ownership, and cleanup after activity removal".into())
}
