use serde::Serialize;

use crate::state::ProfilerState;

#[derive(Serialize)]
struct TraceEvent {
    name: String,
    cat: String,
    ph: &'static str,
    ts: f64,
    dur: f64,
    pid: u32,
    tid: u32,
}

/// Export profiler data as a Chrome Trace Format JSON string.
///
/// Each phase becomes a duration event (ph: "X") on tid 0.
/// Each system becomes a duration event on tid 1.
/// Custom spans use their original thread_id.
pub fn export_chrome_trace(state: &ProfilerState) -> String {
    let mut events: Vec<TraceEvent> = Vec::new();

    for frame in state.frames() {
        let base_us = frame.frame_number as f64 * frame.total_us;

        let mut phase_offset = 0.0;
        for (phase_name, duration_us) in frame.phases.iter() {
            if duration_us > 0.0 {
                events.push(TraceEvent {
                    name: phase_name.to_string(),
                    cat: "phase".to_string(),
                    ph: "X",
                    ts: base_us + phase_offset,
                    dur: duration_us,
                    pid: 1,
                    tid: 0,
                });
            }
            phase_offset += duration_us;
        }

        let mut sys_offset = 0.0;
        for system in &frame.systems {
            events.push(TraceEvent {
                name: system.name.clone(),
                cat: "system".to_string(),
                ph: "X",
                ts: base_us + sys_offset,
                dur: system.duration_us,
                pid: 1,
                tid: 1,
            });
            sys_offset += system.duration_us;
        }

        for span in &frame.spans {
            events.push(TraceEvent {
                name: span.name.clone(),
                cat: "scope".to_string(),
                ph: "X",
                ts: base_us + span.start_us,
                dur: span.duration_us,
                pid: 1,
                tid: 2 + (span.thread_id % 16) as u32,
            });
        }
    }

    serde_json::to_string_pretty(&events).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
#[path = "tests/trace_export/mod.rs"]
mod tests;
