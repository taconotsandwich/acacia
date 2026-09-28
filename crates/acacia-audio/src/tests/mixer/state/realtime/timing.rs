use std::time::Duration;

pub(super) struct Callback {
    pub wall: Duration,
    pub apply: Duration,
    pub cpu: Option<Duration>,
}

/// The CPU interval encloses the wall interval, adding only the timer reads.
/// Reading thread CPU time excludes descheduling and other threads' work.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn thread_cpu() -> Option<Duration> {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes one initialized timespec through a valid pointer.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut value) };
    if result != 0 {
        return None;
    }
    Some(Duration::new(
        value.tv_sec.try_into().ok()?,
        value.tv_nsec.try_into().ok()?,
    ))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn thread_cpu() -> Option<Duration> {
    None
}

pub(super) fn report(timings: &[Callback], maximum: usize) {
    let trace = std::env::var_os("ACACIA_AUDIO_TIMING_TRACE").is_some_and(|value| value == "1");
    for (index, timing) in timings.iter().enumerate() {
        if !trace && index != maximum {
            continue;
        }
        let cpu = timing.cpu.map_or_else(
            || "unavailable".into(),
            |value| format!("{:.6}", value.as_secs_f64() * 1000.0),
        );
        println!(
            "REALTIME_CALLBACK index={index} wall_ms={:.6} apply_ms={:.6} render_ms={:.6} thread_cpu_ms={cpu}",
            timing.wall.as_secs_f64() * 1000.0,
            timing.apply.as_secs_f64() * 1000.0,
            timing.wall.saturating_sub(timing.apply).as_secs_f64() * 1000.0,
        );
    }
}
