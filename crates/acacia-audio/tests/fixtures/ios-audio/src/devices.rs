use std::time::{Duration, Instant};

use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionMediaServicesWereLostNotification,
    AVAudioSessionMediaServicesWereResetNotification, AVAudioSessionRouteChangeNotification,
};
use objc2_foundation::NSNotificationCenter;

// Exercise the actual notification owner inside a packaged iOS process.
#[path = "../../../../src/devices/ios.rs"]
mod notifications;

fn post(index: usize) {
    // SAFETY: the framework owns these constants and the shared audio session.
    unsafe {
        let name = [
            AVAudioSessionRouteChangeNotification,
            AVAudioSessionMediaServicesWereLostNotification,
            AVAudioSessionMediaServicesWereResetNotification,
        ][index]
            .expect("iOS audio notification");
        NSNotificationCenter::defaultCenter()
            .postNotificationName_object(name, Some(&AVAudioSession::sharedInstance()));
    }
}

fn check() -> Result<(), String> {
    for _ in 0..16 {
        let owner = notifications::Notifications::new(std::thread::current())?;
        for index in 0..3 {
            std::thread::park_timeout(Duration::ZERO);
            std::thread::spawn(move || post(index))
                .join()
                .map_err(|_| "notification producer panicked")?;
            let before = Instant::now();
            std::thread::park_timeout(Duration::from_secs(2));
            if before.elapsed() >= Duration::from_secs(1) {
                return Err(format!("iOS notification {index} did not wake its watcher"));
            }
        }
        drop(owner);
        std::thread::park_timeout(Duration::ZERO);
        for index in 0..3 {
            post(index);
        }
        let before = Instant::now();
        std::thread::park_timeout(Duration::from_millis(30));
        if before.elapsed() < Duration::from_millis(20) {
            return Err("retired iOS observer still woke its watcher".into());
        }
    }
    let mut devices = acacia_audio::AudioDevices::new();
    devices
        .watch(Duration::from_secs(120))
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while devices.list().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = devices.default_output();
    devices.unwatch();
    if output.is_none() || devices.is_watching() {
        return Err("iOS device watcher failed enumeration or cleanup".into());
    }
    Ok(())
}

#[no_mangle]
pub extern "C" fn audio_probe_device_notifications() -> i32 {
    match std::thread::spawn(check).join() {
        Ok(Ok(())) => {
            println!("PASS iOS route/loss/reset notifications, 16 observer lifetimes, and watcher cleanup (injected notifications)");
            0
        }
        outcome => {
            eprintln!("FAIL iOS device notifications: {outcome:?}");
            -1
        }
    }
}
