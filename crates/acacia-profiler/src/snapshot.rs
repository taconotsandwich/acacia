use serde::{Deserialize, Serialize};

use crate::data::{GpuPassTiming, PhaseTimings, SpanRecord, SystemTiming};

#[cfg(test)]
fn dur_us(us: f64) -> std::time::Duration {
    std::time::Duration::from_secs_f64(us / 1_000_000.0)
}

/// Summary of a single frame (for timeline bar chart).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameSummary {
    pub frame_number: u64,
    pub total_us: f64,
}

/// Detailed data for a selected frame.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameDetail {
    pub frame_number: u64,
    pub total_us: f64,
    pub phases: PhaseTimings,
    pub systems: Vec<SystemTiming>,
    /// Custom profiling spans recorded this frame (from `scope!()` / `begin`/`end`).
    pub spans: Vec<SpanRecord>,
    pub gpu_passes: Vec<GpuPassTiming>,
}

/// Response payload for profiler snapshot requests.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilerSnapshot {
    pub summaries: Vec<FrameSummary>,
    pub selected_detail: Option<FrameDetail>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::PhaseTimings;

    #[test]
    fn snapshot_serialization_roundtrip() {
        let snapshot = ProfilerSnapshot {
            summaries: vec![
                FrameSummary {
                    frame_number: 0,
                    total_us: 16000.0,
                },
                FrameSummary {
                    frame_number: 1,
                    total_us: 17000.0,
                },
            ],
            selected_detail: Some(FrameDetail {
                frame_number: 1,
                total_us: 17000.0,
                phases: PhaseTimings {
                    early_update: dur_us(100.0),
                    fixed_update: dur_us(200.0),
                    update: dur_us(5000.0),
                    late_update: dur_us(300.0),
                    pre_render: dur_us(1000.0),
                    render: dur_us(10000.0),
                    post_render: dur_us(400.0),
                    fixed_update_iterations: 0,
                },
                systems: vec![SystemTiming {
                    name: "movement".to_string(),
                    phase: "Update".to_string(),
                    duration_us: 150.0,
                    thread_index: 0,
                }],
                spans: vec![],
                gpu_passes: vec![],
            }),
        };

        let json = serde_json::to_string_pretty(&snapshot).unwrap();
        let deserialized: ProfilerSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.summaries.len(), 2);
        assert!(deserialized.selected_detail.is_some());
        let detail = deserialized.selected_detail.unwrap();
        assert_eq!(detail.systems.len(), 1);
        assert_eq!(detail.systems[0].name, "movement");
    }

    #[test]
    fn snapshot_insta() {
        let snapshot = ProfilerSnapshot {
            summaries: vec![
                FrameSummary {
                    frame_number: 100,
                    total_us: 16666.0,
                },
                FrameSummary {
                    frame_number: 101,
                    total_us: 15500.0,
                },
                FrameSummary {
                    frame_number: 102,
                    total_us: 18200.0,
                },
            ],
            selected_detail: Some(FrameDetail {
                frame_number: 101,
                total_us: 15500.0,
                phases: PhaseTimings {
                    early_update: dur_us(50.0),
                    fixed_update: dur_us(3000.0),
                    update: dur_us(4000.0),
                    late_update: dur_us(200.0),
                    pre_render: dur_us(800.0),
                    render: dur_us(7000.0),
                    post_render: dur_us(450.0),
                    fixed_update_iterations: 0,
                },
                systems: vec![
                    SystemTiming {
                        name: "physics_step".to_string(),
                        phase: "FixedUpdate".to_string(),
                        duration_us: 2800.0,
                        thread_index: 0,
                    },
                    SystemTiming {
                        name: "movement".to_string(),
                        phase: "Update".to_string(),
                        duration_us: 1500.0,
                        thread_index: 0,
                    },
                    SystemTiming {
                        name: "animation".to_string(),
                        phase: "Update".to_string(),
                        duration_us: 2000.0,
                        thread_index: 0,
                    },
                ],
                spans: vec![
                    SpanRecord {
                        name: "ai_tick".to_string(),
                        start_us: 100.0,
                        duration_us: 900.0,
                        depth: 0,
                        thread_id: 0,
                    },
                    SpanRecord {
                        name: "pathfind".to_string(),
                        start_us: 150.0,
                        duration_us: 400.0,
                        depth: 1,
                        thread_id: 0,
                    },
                ],
                gpu_passes: vec![
                    GpuPassTiming {
                        name: "shadow_pass".to_string(),
                        duration_us: 1200.0,
                    },
                    GpuPassTiming {
                        name: "main_pass".to_string(),
                        duration_us: 5000.0,
                    },
                ],
            }),
        };

        insta::assert_json_snapshot!(snapshot);
    }
}
