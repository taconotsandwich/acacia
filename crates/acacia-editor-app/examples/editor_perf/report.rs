//! A run's report: what it measured where, as JSON for comparing later and
//! as a table for reading now.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use acacia_gpu::GpuDevice;
use serde::{Deserialize, Serialize};

use crate::measure::{FrameTotal, Phases, SETTLE, Stats, SystemStats};
use crate::rig::Rig;
use crate::scenarios::{self, Measured, Scenario};

/// The costliest systems per scenario printed in [`Report::table`].
///
/// Each system's `share` column is `mean_us / frame_us.mean`. Systems with
/// declared access can overlap on worker threads, so shares are not a partition
/// of the frame and can sum past 100%.
pub const TOP_SYSTEMS: usize = 15;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub tool: String,
    /// The cargo profile the harness was built with.
    pub profile: String,
    pub os: String,
    /// The graphics API the offscreen target was drawn with.
    pub backend: String,
    /// `hardware` or `software`.
    pub adapter: String,
    /// `fixture`, or the name of the project's folder.
    pub project: String,
    /// The frames each scenario ran before its worst frame counts.
    pub settle: usize,
    pub scenarios: Vec<ScenarioReport>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScenarioReport {
    pub name: String,
    pub frames: usize,
    /// Each frame's CPU time.
    pub frame_us: Stats,
    /// The mean CPU time of each part of a frame.
    pub phase_mean_us: Phases,
    /// Every system's CPU time over the scenario's frames, sorted by mean.
    pub systems: Vec<SystemStats>,
    /// Each measured frame's index and CPU time.
    pub frame_totals: Vec<FrameTotal>,
    /// The UI work the scenario's frames did, summed over them.
    pub counters: BTreeMap<String, u64>,
}

impl ScenarioReport {
    /// What `measured`, a run of `scenario`, comes to.
    pub fn of(scenario: Scenario, measured: Measured) -> Self {
        let totals: Vec<f64> = measured.frames.iter().map(|frame| frame.total_us).collect();
        let frame_totals = measured
            .frames
            .iter()
            .enumerate()
            .map(|(index, frame)| FrameTotal {
                index,
                total_us: frame.total_us,
            })
            .collect();
        Self {
            name: scenario.name().to_owned(),
            frames: measured.frames.len(),
            frame_us: Stats::of(&totals, SETTLE),
            phase_mean_us: Phases::mean(&measured.frames),
            systems: SystemStats::of(&measured.frames),
            frame_totals,
            counters: measured.counters,
        }
    }
}

impl Report {
    /// Run each of `scenarios` for `frames` frames on a fresh editor over
    /// `project`, or over the fixture world, drawing with `gpu`.
    pub fn measure(gpu: &GpuDevice, project: Option<&Path>, scenarios: &[Scenario], frames: usize) -> Self {
        Self::run(gpu, project, scenarios, frames, true)
    }

    /// Exercise the same interactions and counters without measuring frame costs.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn exercise(gpu: &GpuDevice, project: Option<&Path>, scenarios: &[Scenario], frames: usize) -> Self {
        Self::run(gpu, project, scenarios, frames, false)
    }

    fn run(gpu: &GpuDevice, project: Option<&Path>, scenarios: &[Scenario], frames: usize, timing: bool) -> Self {
        if !timing {
            acacia_ecs::enable_profiling(false);
        }
        let adapter = if gpu.adapter_info().device_class == acacia_rhi::DeviceClass::Software {
            "software"
        } else {
            "hardware"
        };
        let project_name = project.map_or_else(
            || "fixture".to_owned(),
            |root| {
                root.file_name().map_or_else(
                    || root.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                )
            },
        );
        let scenarios = scenarios
            .iter()
            .map(|&scenario| {
                let mut rig = Rig::open(project, gpu);
                let measured = if timing {
                    scenarios::measure(&mut rig, scenario, frames, &mut |_| {})
                } else {
                    scenarios::exercise(&mut rig, scenario, frames, &mut |_| {})
                };
                rig.close();
                ScenarioReport::of(scenario, measured)
            })
            .collect();
        Report {
            tool: "editor-perf".to_owned(),
            profile: if cfg!(debug_assertions) { "debug" } else { "release" }.to_owned(),
            os: std::env::consts::OS.to_owned(),
            backend: graphics_api(gpu),
            adapter: adapter.to_owned(),
            project: project_name,
            settle: SETTLE,
            scenarios,
        }
    }

    /// Timings in milliseconds, then counters, a column per scenario.
    pub fn table(&self) -> String {
        let mut rows: Vec<(String, Vec<String>)> = Vec::new();
        let ms = |us: f64| format!("{:.2}", us / 1_000.0);
        let timing = |label: &str, pick: &dyn Fn(&ScenarioReport) -> f64| {
            (
                label.to_owned(),
                self.scenarios.iter().map(|scenario| ms(pick(scenario))).collect(),
            )
        };
        rows.push((
            "frames".to_owned(),
            self.scenarios
                .iter()
                .map(|scenario| scenario.frames.to_string())
                .collect(),
        ));
        rows.push(timing("p50 ms", &|s| s.frame_us.p50));
        rows.push(timing("p90 ms", &|s| s.frame_us.p90));
        rows.push(timing("p99 ms", &|s| s.frame_us.p99));
        rows.push(timing("worst ms", &|s| s.frame_us.worst_after_settle));
        rows.push(timing("update ms", &|s| s.phase_mean_us.update));
        rows.push(timing("style ms", &|s| s.phase_mean_us.style));
        rows.push(timing("layout ms", &|s| s.phase_mean_us.layout));
        rows.push(timing("paint ms", &|s| s.phase_mean_us.paint));
        rows.push(timing("present ms", &|s| s.phase_mean_us.present));
        let names: std::collections::BTreeSet<&String> = self
            .scenarios
            .iter()
            .flat_map(|scenario| scenario.counters.keys())
            .collect();
        for name in names {
            rows.push((
                name.clone(),
                self.scenarios
                    .iter()
                    .map(|scenario| scenario.counters.get(name).copied().unwrap_or(0).to_string())
                    .collect(),
            ));
        }
        let header: Vec<String> = self.scenarios.iter().map(|s| s.name.clone()).collect();
        let mut out = format!(
            "editor-perf {} {} {} {} project {} (worst after {} frames)\n",
            self.profile, self.os, self.backend, self.adapter, self.project, self.settle
        );
        let label_width = rows.iter().map(|(label, _)| label.len()).max().unwrap_or(0);
        let width = rows
            .iter()
            .flat_map(|(_, cells)| cells.iter().map(String::len))
            .chain(header.iter().map(String::len))
            .max()
            .unwrap_or(0);
        let line = |out: &mut String, label: &str, cells: &[String]| {
            let _ = write!(out, "{label:<label_width$}");
            for cell in cells {
                let _ = write!(out, "  {cell:>width$}");
            }
            out.push('\n');
        };
        line(&mut out, "", &header);
        for (label, cells) in &rows {
            line(&mut out, label, cells);
        }
        self.write_systems(&mut out);
        out
    }

    fn write_systems(&self, out: &mut String) {
        struct SystemRow<'a> {
            name: &'a str,
            phase: &'a str,
            mean: String,
            worst: String,
            share: String,
        }
        if self.scenarios.iter().all(|scenario| scenario.systems.is_empty()) {
            return;
        }
        let ms = |us: f64| format!("{:.2}", us / 1_000.0);
        let share = |mean_us: f64, frame_mean_us: f64| {
            let pct = if frame_mean_us > 0.0 {
                mean_us / frame_mean_us * 100.0
            } else {
                0.0
            };
            format!("{pct:.1}%")
        };
        let shown: Vec<(&ScenarioReport, Vec<SystemRow<'_>>)> = self
            .scenarios
            .iter()
            .filter(|scenario| !scenario.systems.is_empty())
            .map(|scenario| {
                let rows = scenario
                    .systems
                    .iter()
                    .take(TOP_SYSTEMS)
                    .map(|system| SystemRow {
                        name: &system.name,
                        phase: &system.phase,
                        mean: ms(system.mean_us),
                        worst: ms(system.worst_us),
                        share: share(system.mean_us, scenario.frame_us.mean),
                    })
                    .collect();
                (scenario, rows)
            })
            .collect();
        let max_width = |header: &str, pick: fn(&SystemRow<'_>) -> usize| {
            shown
                .iter()
                .flat_map(|(_, rows)| rows.iter().map(pick))
                .max()
                .unwrap_or(0)
                .max(header.len())
        };
        let name_width = max_width("system", |row| row.name.len());
        let phase_width = max_width("phase", |row| row.phase.len());
        let mean_width = max_width("mean ms", |row| row.mean.len());
        let worst_width = max_width("worst ms", |row| row.worst.len());
        let share_width = max_width("share", |row| row.share.len());
        for (scenario, rows) in shown {
            let _ = writeln!(
                out,
                "\n{} (mean {} ms, top {} of {} systems)",
                scenario.name,
                ms(scenario.frame_us.mean),
                rows.len(),
                scenario.systems.len(),
            );
            let _ = writeln!(
                out,
                "{:<name_width$}  {:<phase_width$}  {:>mean_width$}  {:>worst_width$}  {:>share_width$}",
                "system", "phase", "mean ms", "worst ms", "share",
            );
            for row in rows {
                let _ = writeln!(
                    out,
                    "{:<name_width$}  {:<phase_width$}  {:>mean_width$}  {:>worst_width$}  {:>share_width$}",
                    row.name, row.phase, row.mean, row.worst, row.share,
                );
            }
        }
    }
}

/// The graphics API `gpu` draws with, or the name of its backend for one
/// this harness does not know.
fn graphics_api(gpu: &GpuDevice) -> String {
    use acacia_rhi::BackendId;
    let backend = gpu.backend();
    [
        (BackendId::VULKAN, "Vulkan"),
        (BackendId::METAL, "Metal"),
        (BackendId::WGPU, "wgpu"),
    ]
    .into_iter()
    .find(|(id, _)| *id == backend.id)
    .map_or_else(|| backend.name.clone(), |(_, api)| api.to_owned())
}
