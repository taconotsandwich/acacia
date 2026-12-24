//! What one frame cost, by the part of the editor's frame and the systems it
//! was spent in, from the engine's schedule profiler, and the statistics a
//! report gives a scenario's frames.

use std::collections::BTreeMap;

use acacia_ecs::FrameTimingData;
use serde::{Deserialize, Serialize};

/// The frames a scenario runs before its worst frame counts: its first
/// frames start the input the rest repeat.
pub const SETTLE: usize = 10;

/// The systems that resolve style: the cascade and what animates over it.
const STYLE: &[&str] = &[
    "ui_css_load_system",
    "ui_css_restyle_system",
    "ui_style_resolution_system",
];

/// The systems that lay out boxes and the text in them.
const LAYOUT: &[&str] = &[
    "ui_layout_system",
    "ui_text_shaping_system",
    "ui_popup_placement_system",
    "ui_surface_layout_system",
];

/// Microseconds of a frame, or their mean over frames, by part: `paint` is
/// the rest of `PreRender`, `present` is `Render` and `PostRender`, and
/// `update` is everything else, the editor's own systems among them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Phases {
    pub update: f64,
    pub style: f64,
    pub layout: f64,
    pub paint: f64,
    pub present: f64,
}

impl Phases {
    pub fn mean(frames: &[Frame]) -> Self {
        let count = frames.len().max(1) as f64;
        let sum = |part: fn(&Phases) -> f64| frames.iter().map(|frame| part(&frame.phases)).sum::<f64>() / count;
        Self {
            update: sum(|phases| phases.update),
            style: sum(|phases| phases.style),
            layout: sum(|phases| phases.layout),
            paint: sum(|phases| phases.paint),
            present: sum(|phases| phases.present),
        }
    }
}

/// The last segment of a `std::any::type_name` system path, keeping the
/// enclosing segment when the item itself is `{{closure}}`.
fn short_name(name: &str) -> &str {
    if let Some(prefix) = name.strip_suffix("::{{closure}}").filter(|prefix| !prefix.is_empty()) {
        let start = prefix.rfind("::").map_or(0, |index| index + 2);
        &name[start..]
    } else {
        name.rsplit("::").next().unwrap_or(name)
    }
}

/// One measured frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub total_us: f64,
    pub phases: Phases,
    /// Microseconds spent in each `(short_name, phase)` system in this frame.
    pub systems: BTreeMap<(String, String), f64>,
}

impl Frame {
    pub fn from_timings(timings: &FrameTimingData) -> Self {
        let [_, _, _, _, pre_render, render, post_render] = timings.phase_us;
        let (mut style, mut layout, mut pre_render_layout) = (0.0, 0.0, 0.0);
        let mut systems: BTreeMap<(String, String), f64> = BTreeMap::new();
        for entry in &timings.system_timings {
            let name = short_name(&entry.name);
            *systems.entry((name.to_owned(), entry.phase.clone())).or_default() += entry.duration_us;
            let part = if STYLE.contains(&name) {
                &mut style
            } else if LAYOUT.contains(&name) {
                &mut layout
            } else {
                continue;
            };
            *part += entry.duration_us;
            if entry.phase == "PreRender" {
                pre_render_layout += entry.duration_us;
            }
        }
        let paint = (pre_render - pre_render_layout).max(0.0);
        let present = render + post_render;
        let update = (timings.total_us - style - layout - paint - present).max(0.0);
        Self {
            total_us: timings.total_us,
            phases: Phases {
                update,
                style,
                layout,
                paint,
                present,
            },
            systems,
        }
    }
}

/// One measured frame's index in a scenario and CPU time, in microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameTotal {
    pub index: usize,
    pub total_us: f64,
}

/// One system's CPU time over a scenario's measured frames, in microseconds,
/// keyed by its short name and schedule phase.
///
/// Systems with declared access can run in parallel on worker threads, so
/// system durations can overlap within a single frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemStats {
    pub name: String,
    pub phase: String,
    pub mean_us: f64,
    pub worst_us: f64,
}

impl SystemStats {
    pub fn of(frames: &[Frame]) -> Vec<Self> {
        let count = frames.len().max(1) as f64;
        let mut totals: BTreeMap<(String, String), (f64, f64)> = BTreeMap::new();
        for frame in frames {
            for ((name, phase), &duration_us) in &frame.systems {
                let (sum, worst) = totals.entry((name.clone(), phase.clone())).or_insert((0.0, 0.0));
                *sum += duration_us;
                *worst = worst.max(duration_us);
            }
        }
        let mut systems: Vec<Self> = totals
            .into_iter()
            .map(|((name, phase), (sum, worst_us))| Self {
                name,
                phase,
                mean_us: sum / count,
                worst_us,
            })
            .collect();
        systems.sort_by(|left, right| {
            right
                .mean_us
                .total_cmp(&left.mean_us)
                .then_with(|| right.worst_us.total_cmp(&left.worst_us))
                .then_with(|| left.name.cmp(&right.name))
                .then_with(|| left.phase.cmp(&right.phase))
        });
        systems
    }
}

/// The distribution of a scenario's frame times, in microseconds.
/// Percentiles are nearest-rank over every frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub p50: f64,
    pub p90: f64,
    pub p99: f64,
    pub mean: f64,
    pub stdev: f64,
    pub worst_after_settle: f64,
}

impl Stats {
    pub fn of(samples: &[f64], settle: usize) -> Self {
        let mut sorted = samples.to_vec();
        sorted.sort_by(f64::total_cmp);
        let rank = |fraction: f64| {
            let rank = (fraction * sorted.len() as f64).ceil() as usize;
            sorted.get(rank.max(1) - 1).copied().unwrap_or(0.0)
        };
        let count = samples.len().max(1) as f64;
        let mean = samples.iter().sum::<f64>() / count;
        let variance =
            samples.iter().map(|sample| (sample - mean).powi(2)).sum::<f64>() / (samples.len().max(2) - 1) as f64;
        Self {
            p50: rank(0.5),
            p90: rank(0.9),
            p99: rank(0.99),
            mean,
            stdev: variance.sqrt(),
            worst_after_settle: samples.iter().skip(settle).copied().fold(0.0, f64::max),
        }
    }
}
