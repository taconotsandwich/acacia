use acacia_ui_script::{UiCollectionRow, UiCollectionRows};
use std::{collections::BTreeMap, sync::Arc};

use acacia_core::Resource;
use acacia_editor_host::{
    profiler_projection as rows, render_coordinator::tick::ProfilerPanelUpdate, session_thread::SessionHandle,
};
use acacia_profiler::{ProfilerDetailLevel, ProfilerTarget};
use acacia_ui_api::{
    UiActionPayloadData, UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase, UiLengthPercentage, UiPropertyId,
    UiValueData,
};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};

use crate::{
    collection_elements::CollectionElements,
    elements::Elements,
    platform::{EditorPlatform, PlatformRequest},
    presentation::{flag, text},
};

#[derive(Default, Clone)]
pub struct EditorProfiler {
    pub revision: u64,
    pub frame: Option<Arc<ProfilerPanelUpdate>>,
}
impl Resource for EditorProfiler {}

impl EditorProfiler {
    pub fn receive(&mut self, frame: ProfilerPanelUpdate) {
        self.frame = Some(Arc::new(frame));
        self.revision = self.revision.wrapping_add(1);
    }
}

#[derive(Clone, Default)]
pub struct Profiler {
    document: Option<(UiDocumentInstanceId, u32)>,
    revision: u64,
    items: CollectionElements,
}

impl Profiler {
    pub fn current(&self, data: &EditorProfiler) -> bool {
        self.revision == data.revision
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        self.items.poll(snapshot)
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
        platform: &mut EditorPlatform,
    ) -> Option<Result<(), String>> {
        match (event.authored_id(), event.what(), event.payload()) {
            ("profiler-export", (UiEventId::Command, UiEventPhase::End), _) => {
                if !platform.dialog_open {
                    platform.requests.push(PlatformRequest::ExportTrace);
                }
            }
            ("profiler-frame", (UiEventId::Command, UiEventPhase::End), _) => {
                let frame = event.item_text_key()?.parse::<u64>().ok()?;
                session.with_services(move |services| services.select_profiler_frame(frame))?;
            }
            (
                id @ ("profiler-target-viewport" | "profiler-target-play" | "profiler-target-remote"),
                (UiEventId::Command, UiEventPhase::End),
                _,
            ) => {
                let target = match id {
                    "profiler-target-viewport" => ProfilerTarget::EditorViewport,
                    "profiler-target-play" => ProfilerTarget::PlayMode,
                    _ => ProfilerTarget::Remote,
                };
                session.with_services(move |services| services.set_profiler_target(target))?;
            }
            (
                id @ ("profiler-detail-minimal" | "profiler-detail-standard" | "profiler-detail-detailed"),
                (UiEventId::Command, UiEventPhase::End),
                _,
            ) => {
                let level = match id {
                    "profiler-detail-minimal" => ProfilerDetailLevel::Minimal,
                    "profiler-detail-standard" => ProfilerDetailLevel::Standard,
                    _ => ProfilerDetailLevel::Detailed,
                };
                session.with_services(move |services| services.set_profiler_detail_level(level))?;
            }
            (
                id @ ("profiler-enabled" | "profiler-live" | "profiler-gpu-toggle"),
                (UiEventId::Change, UiEventPhase::End),
                Some(UiActionPayloadData::Value(value)),
            ) if event.changed() == Some(UiPropertyId::VALUE) => {
                let UiValueData::Boolean(enabled) = value.data().ok()? else {
                    return None;
                };
                let enabled = enabled.get();
                match id {
                    "profiler-enabled" => {
                        session.with_services(move |services| services.set_profiling_enabled(enabled))?;
                    }
                    "profiler-live" => {
                        session.with_services(move |services| services.follow_live_profiler(enabled))?;
                    }
                    _ => {
                        session.with_services(move |services| services.set_profiler_gpu_enabled(enabled))?;
                    }
                }
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        data: &EditorProfiler,
        view: &acacia_editor::presentation::ProfilerView,
        elements: &Elements,
        collections: &mut UiCollectionRows,
    ) {
        if self.document != Some((document, generation)) {
            self.items.clear(commands);
            self.document = Some((document, generation));
        }
        let frame_data = data.frame.as_deref();
        let enabled = frame_data.is_some_and(|frame| frame.enabled);
        let target = frame_data.map_or(view.target, |frame| frame.target);
        let gpu_enabled = frame_data.map_or(view.gpu_profiling, |frame| frame.config.gpu_profiling);
        let detail_level = frame_data.map_or(view.detail_level, |frame| frame.config.detail_level);
        flag(commands, document, "profiler-enabled", enabled);
        flag(commands, document, "profiler-live", view.follow_live);
        flag(commands, document, "profiler-gpu-enabled", gpu_enabled);
        for (binding, active) in [
            ("profiler-target-viewport", target == ProfilerTarget::EditorViewport),
            ("profiler-target-play", target == ProfilerTarget::PlayMode),
            ("profiler-target-remote", target == ProfilerTarget::Remote),
            ("profiler-detail-minimal", detail_level == ProfilerDetailLevel::Minimal),
            (
                "profiler-detail-standard",
                detail_level == ProfilerDetailLevel::Standard,
            ),
            (
                "profiler-detail-detailed",
                detail_level == ProfilerDetailLevel::Detailed,
            ),
        ] {
            text(commands, document, binding, if active { "active" } else { "" });
        }

        let snapshot = frame_data.map(|frame| &frame.snapshot);
        let detail = snapshot.and_then(|snapshot| snapshot.selected_frame.as_ref());
        let target_label = match target {
            ProfilerTarget::EditorViewport => "Viewport",
            ProfilerTarget::PlayMode => "Play",
            ProfilerTarget::Remote => "Remote",
        };
        let target_note = frame_data.and_then(|frame| frame.target_note.as_deref());
        let status = match (detail, target_note) {
            (Some(detail), _) => format!("{target_label} | {}", rows::profiler_status(detail)),
            (None, Some(note)) => format!("{target_label} | {note}"),
            (None, None) => format!("{target_label} | No frames captured"),
        };
        text(commands, document, "profiler-status", &status);
        let bars = snapshot
            .map(|snapshot| rows::frame_summary_rows(&snapshot.summaries, detail.map(|detail| detail.frame_number)))
            .unwrap_or_default();
        flag(commands, document, "profiler-empty", bars.is_empty());
        let empty_text = target_note.unwrap_or("No frames captured. Enable Profiling and run or render a frame.");
        text(commands, document, "profiler-empty-text", empty_text);
        // A bar's height comes with its row, so the newest frames stand at
        // theirs on the update they arrive however many arrive together.
        collections.publish(
            commands,
            document,
            "profiler-frames",
            bars.iter()
                .map(|bar| {
                    UiCollectionRow::new(bar.frame.to_string())
                        .text(
                            "class",
                            if bar.selected {
                                "selected"
                            } else if bar.over_budget {
                                "over-budget"
                            } else {
                                ""
                            },
                        )
                        .text("height", bar_height(bar.height_frac))
                })
                .collect(),
        );
        // Each phase fill and span keeps its element while its row stays, so
        // a streamed frame only restyles them.
        let mut geometry = BTreeMap::new();
        let phases = detail.map(rows::phase_rows).unwrap_or_default();
        collections.publish(
            commands,
            document,
            "profiler-phases",
            phases
                .iter()
                .map(|row| {
                    geometry.insert(
                        format!("phase:{}", row.name),
                        ("width", UiLengthPercentage::percent(100.0 * row.frac)),
                    );
                    UiCollectionRow::new(&row.name)
                        .text("name", &row.name)
                        .text("duration", &row.ms_text)
                })
                .collect(),
        );
        if let Some(element) = elements.get("profiler-phases") {
            for row in &phases {
                self.items.request(
                    commands,
                    element,
                    format!("phase:{}", row.name),
                    &row.name,
                    "profiler-phase-fill",
                    false,
                );
            }
        }
        let systems = detail.map(rows::system_rows).unwrap_or_default();
        collections.publish(
            commands,
            document,
            "profiler-systems",
            systems
                .into_iter()
                .enumerate()
                .map(|(index, row)| {
                    UiCollectionRow::new(index.to_string())
                        .text("name", row.name)
                        .text("scope", row.phase)
                        .text("duration", row.ms_text)
                })
                .collect(),
        );
        let spans = detail.map(rows::span_rows).unwrap_or_default();
        flag(commands, document, "profiler-no-spans", spans.is_empty());
        collections.publish(
            commands,
            document,
            "profiler-spans",
            spans
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    geometry.insert(
                        format!("span:{index}"),
                        (
                            "padding-left",
                            UiLengthPercentage::px(4.0 + row.depth.max(0) as f32 * acacia_editor_theme::INDENT_STEP),
                        ),
                    );
                    UiCollectionRow::new(index.to_string())
                        .text("name", &row.name)
                        .text("duration", &row.ms_text)
                })
                .collect(),
        );
        if let Some(element) = elements.get("profiler-spans") {
            for index in 0..spans.len() {
                let key = index.to_string();
                self.items
                    .request(commands, element, format!("span:{key}"), &key, "profiler-span", false);
            }
        }
        let gpu = detail.map(rows::gpu_pass_rows).unwrap_or_default();
        flag(commands, document, "profiler-no-gpu", gpu.is_empty());
        // The caption widens the column while it shows, as in Slint.
        text(
            commands,
            document,
            "profiler-gpu-class",
            if gpu.is_empty() { "uncaptured" } else { "" },
        );
        collections.publish(
            commands,
            document,
            "profiler-gpu",
            gpu.into_iter()
                .enumerate()
                .map(|(index, row)| {
                    UiCollectionRow::new(index.to_string())
                        .text("name", row.name)
                        .text("duration", row.ms_text)
                })
                .collect(),
        );
        let counters = frame_data.map(|frame| frame.counters.as_slice()).unwrap_or_default();
        flag(commands, document, "profiler-no-counters", counters.is_empty());
        collections.publish(
            commands,
            document,
            "profiler-counters",
            counters
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    UiCollectionRow::new(index.to_string())
                        .text("name", &row.name)
                        .text("value", &row.value_text)
                })
                .collect(),
        );
        let gauges = frame_data.map(|frame| frame.gauges.as_slice()).unwrap_or_default();
        flag(commands, document, "profiler-no-gauges", gauges.is_empty());
        collections.publish(
            commands,
            document,
            "profiler-gauges",
            gauges
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    UiCollectionRow::new(index.to_string())
                        .text("name", &row.name)
                        .text("value", &row.value_text)
                })
                .collect(),
        );
        self.items.retain(commands, |key, element, commands| {
            let Some((property, value)) = geometry.get(key) else {
                return false;
            };
            crate::presentation::set_length(commands, element, property, *value);
            true
        });
        self.revision = data.revision;
    }
}

/// The class that stands a bar at its share of the sparkline's 50 px, to the
/// whole pixel; a bar too short to show wears none.
fn bar_height(frac: f32) -> String {
    match (50.0 * frac).round() as u32 {
        0 => String::new(),
        px => format!("h{px}"),
    }
}
