use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionMediaServicesWereLostNotification,
    AVAudioSessionMediaServicesWereResetNotification, AVAudioSessionRouteChangeNotification,
};
use objc2_foundation::NSNotificationCenter;

// Exercise the actual notification owner inside a packaged iOS process.
use acacia_audio_device::devices::ios as notifications;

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

fn deliver(index: usize, timed: bool, delivered: &AtomicU64) -> Result<Option<Duration>, String> {
    let (ready, receiving_ready) = mpsc::sync_channel(0);
    let (trigger, receiving_trigger) = mpsc::sync_channel(0);
    let producer = std::thread::spawn(move || -> Result<Option<Instant>, String> {
        ready.send(()).map_err(|_| "notification watcher stopped")?;
        receiving_trigger
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "notification producer was not triggered")?;
        let started = timed.then(Instant::now);
        post(index);
        Ok(started)
    });
    receiving_ready
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "notification producer did not become ready")?;
    trigger
        .send(())
        .map_err(|_| "notification producer stopped before delivery")?;
    let woken = if timed {
        let deadline = Instant::now() + Duration::from_secs(2);
        Some(loop {
            std::thread::park_timeout(deadline.saturating_duration_since(Instant::now()));
            let woken = Instant::now();
            if delivered.load(Ordering::Acquire) == index as u64 + 1 {
                break woken;
            }
            if woken >= deadline {
                return Err(format!("iOS notification {index} did not wake its watcher"));
            }
        })
    } else {
        None
    };
    let started = producer
        .join()
        .map_err(|_| "notification producer panicked")??;
    if delivered.load(Ordering::Acquire) != index as u64 + 1 {
        return Err(format!(
            "iOS notification {index} was not delivered synchronously"
        ));
    }
    Ok(started
        .zip(woken)
        .map(|(started, woken)| woken.duration_since(started)))
}

fn check(timed: bool) -> Result<Duration, String> {
    let mut maximum = Duration::ZERO;
    for _ in 0..16 {
        let owner = notifications::Notifications::new(std::thread::current())?;
        let delivered = owner.delivered();
        for index in 0..3 {
            std::thread::park_timeout(Duration::ZERO);
            if let Some(elapsed) = deliver(index, timed, &delivered)? {
                maximum = maximum.max(elapsed);
            }
        }
        drop(owner);
        std::thread::park_timeout(Duration::ZERO);
        let retired = delivered.load(Ordering::Acquire);
        for index in 0..3 {
            post(index);
        }
        if delivered.load(Ordering::Acquire) != retired {
            return Err("retired iOS observer still delivered a notification".into());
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
    Ok(maximum)
}

#[no_mangle]
pub extern "C" fn audio_probe_device_notifications() -> i32 {
    match std::thread::spawn(|| check(false)).join() {
        Ok(Ok(_)) => {
            println!(
                "PASS iOS route/loss/reset notifications, 16 observer lifetimes, and watcher cleanup (injected notifications)"
            );
            0
        }
        outcome => {
            eprintln!("FAIL iOS device notifications: {outcome:?}");
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn audio_bench_device_notifications() -> i32 {
    match std::thread::spawn(|| check(true)).join() {
        Ok(Ok(maximum)) => {
            println!(
                r#"ACACIA_BENCH {{"case":"audio.ios.notification-wake","metric":"nanoseconds","value":{}}}"#,
                maximum.as_nanos()
            );
            0
        }
        outcome => {
            eprintln!("FAIL iOS notification benchmark: {outcome:?}");
            -1
        }
    }
}
