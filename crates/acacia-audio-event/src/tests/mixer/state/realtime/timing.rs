pub(super) use crate::test_timing::thread_cpu;
use std::time::Duration;

pub(super) struct Callback {
    pub wall: Duration,
    pub apply: Duration,
    pub cpu: Option<Duration>,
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
        let off_cpu = timing.cpu.map_or_else(
            || "unavailable".into(),
            |cpu| {
                format!(
                    "{:.6}",
                    timing.wall.saturating_sub(cpu).as_secs_f64() * 1000.0
                )
            },
        );
        println!(
            "REALTIME_CALLBACK index={index} wall_ms={:.6} apply_ms={:.6} render_ms={:.6} thread_cpu_ms={cpu} off_cpu_ms={off_cpu}",
            timing.wall.as_secs_f64() * 1000.0,
            timing.apply.as_secs_f64() * 1000.0,
            timing.wall.saturating_sub(timing.apply).as_secs_f64() * 1000.0,
        );
    }
}
