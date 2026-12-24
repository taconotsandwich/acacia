use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::snapshot::ProfilerFrameRange;
use crate::state::ProfilerState;

#[derive(Serialize)]
struct TraceEvent {
    name: String,
    cat: String,
    ph: &'static str,
    ts: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    dur: Option<f64>,
    pid: u32,
    tid: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    args: Option<Map<String, Value>>,
}

fn counter_args(value: Value) -> Map<String, Value> {
    let mut args = Map::new();
    args.insert("value".to_string(), value);
    args
}

/// Export profiler data as a Chrome Trace Format JSON string.
///
/// The resulting JSON is an array of trace events loadable in Chrome
/// `about:tracing` and Perfetto (`ui.perfetto.dev`). The oldest frame kept is
/// at 0 and each one starts where the one before it ends. When `range` is
/// `Some`, only frames within `[start_frame, end_frame]` inclusive are exported.
pub fn export_chrome_trace(state: &ProfilerState, range: Option<ProfilerFrameRange>) -> String {
    let mut events: Vec<TraceEvent> = Vec::new();
    let mut end_us = 0.0;

    for frame in state.frames() {
        let base_us = end_us;
        end_us += frame.total_us;
        if let Some(range) = range
            && (frame.frame_number < range.start_frame || frame.frame_number > range.end_frame)
        {
            continue;
        }

        let mut phase_offset = 0.0;
        for (phase_name, duration_us) in frame.phases.iter() {
            if duration_us > 0.0 {
                events.push(TraceEvent {
                    name: phase_name.to_string(),
                    cat: "phase".to_string(),
                    ph: "X",
                    ts: base_us + phase_offset,
                    dur: Some(duration_us),
                    pid: 1,
                    tid: 0,
                    args: None,
                });
            }
            phase_offset += duration_us;
        }

        for system in &frame.systems {
            events.push(TraceEvent {
                name: system.name.clone(),
                cat: "system".to_string(),
                ph: "X",
                ts: base_us + system.start_us,
                dur: Some(system.duration_us),
                pid: 1,
                tid: 10 + (system.thread_index as u32),
                args: None,
            });
        }

        for span in &frame.spans {
            events.push(TraceEvent {
                name: span.name.clone(),
                cat: "scope".to_string(),
                ph: "X",
                ts: base_us + span.start_us,
                dur: Some(span.duration_us),
                pid: 1,
                tid: 100 + (span.thread_id % 64) as u32,
                args: None,
            });
        }

        let mut gpu_offset = 0.0;
        for pass in &frame.gpu_passes {
            if pass.duration_us > 0.0 {
                events.push(TraceEvent {
                    name: pass.name.clone(),
                    cat: "gpu".to_string(),
                    ph: "X",
                    ts: base_us + gpu_offset,
                    dur: Some(pass.duration_us),
                    pid: 2,
                    tid: 0,
                    args: None,
                });
            }
            gpu_offset += pass.duration_us;
        }

        for counter in &frame.counters {
            events.push(TraceEvent {
                name: counter.name.clone(),
                cat: "counter".to_string(),
                ph: "C",
                ts: base_us,
                dur: None,
                pid: 1,
                tid: 0,
                args: Some(counter_args(json!(counter.value))),
            });
        }

        for gauge in &frame.gauges {
            events.push(TraceEvent {
                name: gauge.name.clone(),
                cat: "gauge".to_string(),
                ph: "C",
                ts: base_us,
                dur: None,
                pid: 1,
                tid: 0,
                args: Some(counter_args(json!(gauge.value))),
            });
        }
    }

    serde_json::to_string(&events).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
#[path = "tests/trace_export/mod.rs"]
mod tests;
