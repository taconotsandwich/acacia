//! The event's timeline: its markers, regions, loop and actions, and the tempo
//! its voices play at. The DSP clock schedules what this authors; the panel only
//! writes what the runtime reads.

use acacia_audio::event::CurveShape;
use acacia_audio::{AudioEventDefinition, Instrument, TimeStretchQuality};
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{CurveEdit, UiAction};

use crate::document::{AudioPanel, CurveOutcome, Diagnostic, PanelHost, action_text, audio_panel};
use crate::event::{EVENT_DATA_TYPE, instrument_kind};

use super::fields::{edit_event, error, holds_voices, number, refusal, show_part};
use super::marker_strip::{MarkerStrip, marker_curve, write_points};
use super::timeline_rows::{
    actions_text, loop_text, markers_text, parse_actions, parse_loop, parse_markers, parse_regions,
    regions_text,
};

pub(super) const MARKERS: &str = "timeline-markers";
pub(super) const REGIONS: &str = "timeline-regions";
pub(super) const LOOP: &str = "timeline-loop";
pub(super) const ACTIONS: &str = "timeline-actions";
pub(super) const TEMPO: &str = "stretch-tempo";
pub(super) const TRANSPOSE: &str = "stretch-transpose";
pub(super) const LOW_LATENCY: &str = "stretch-low-latency";
pub(super) const BALANCED: &str = "stretch-balanced";
pub(super) const HIGH_QUALITY: &str = "stretch-high-quality";
const QUALITY: &str = "stretch-quality";
const NOTE: &str = "timeline-note";
const FIELDS: &str = "timeline-part-fields";
const STRETCH: &str = "timeline-part-stretch";
const QUALITIES: &str = "timeline-part-quality";

acacia_editor_rs::package_asset!("music/timeline.html");

audio_panel! {
    id: "acacia-audio.music.timeline",
    title: "Timeline",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/music/timeline.html",
    landmark: MARKERS,
    order: 60,
    actions: &[
        MARKERS, REGIONS, LOOP, ACTIONS, TEMPO, TRANSPOSE, LOW_LATENCY, BALANCED, HIGH_QUALITY,
        "markers-surface", "markers-cancel", "markers-delete", "markers-zoom-in", "markers-zoom-out",
        "markers-point-0", "markers-point-1", "markers-point-2", "markers-point-3",
        "markers-point-4", "markers-point-5", "markers-point-6", "markers-point-7",
        "markers-point-8", "markers-point-9", "markers-point-10", "markers-point-11",
        "markers-point-12", "markers-point-13", "markers-point-14", "markers-point-15",
        "markers-insert-0", "markers-insert-1", "markers-insert-2", "markers-insert-3",
        "markers-insert-4", "markers-insert-5", "markers-insert-6", "markers-insert-7",
        "markers-insert-8", "markers-insert-9", "markers-insert-10", "markers-insert-11",
        "markers-insert-12", "markers-insert-13", "markers-insert-14",
    ],
    make: || Box::new(TimelinePanel::default()),
}

/// An event without voices of its own holds no timeline: the runtime refuses one.
fn may_edit(event: &AudioEventDefinition) -> Result<(), Diagnostic> {
    if holds_voices(&event.instrument) {
        return Ok(());
    }
    Err(error(
        "timeline",
        format!(
            "A {} instrument holds no timeline of its own.",
            instrument_kind(&event.instrument)
        ),
    ))
}

/// Whether the instrument has audio to play at a tempo.
fn stretches(instrument: &Instrument) -> bool {
    !matches!(
        instrument,
        Instrument::Command { .. } | Instrument::Snapshot { .. }
    )
}

fn may_stretch(event: &AudioEventDefinition) -> Result<(), Diagnostic> {
    if stretches(&event.instrument) {
        return Ok(());
    }
    Err(error(
        "time_stretch",
        format!(
            "A {} instrument has no audio to play at a tempo.",
            instrument_kind(&event.instrument)
        ),
    ))
}

/// The text of a field.
pub(super) fn apply_text(
    event: &mut AudioEventDefinition,
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    match id {
        MARKERS => {
            may_edit(event)?;
            event.timeline.markers = parse_markers(text)?;
        }
        REGIONS => {
            may_edit(event)?;
            event.timeline.regions = parse_regions(text)?;
        }
        LOOP => {
            may_edit(event)?;
            event.timeline.loop_region = parse_loop(text)?;
        }
        ACTIONS => {
            may_edit(event)?;
            event.timeline.actions = parse_actions(text)?;
        }
        TEMPO => {
            may_stretch(event)?;
            event.time_stretch.tempo = number("time_stretch.tempo", text)?;
        }
        TRANSPOSE => {
            may_stretch(event)?;
            event.time_stretch.transpose_semitones =
                number("time_stretch.transpose_semitones", text)?;
        }
        _ => {}
    }
    Ok(())
}

fn quality_of(id: &str) -> Option<TimeStretchQuality> {
    match id {
        LOW_LATENCY => Some(TimeStretchQuality::LowLatency),
        BALANCED => Some(TimeStretchQuality::Balanced),
        HIGH_QUALITY => Some(TimeStretchQuality::HighQuality),
        _ => None,
    }
}

/// The press of a button. Processing quality belongs to the leaf events.
pub(super) fn apply_click(event: &mut AudioEventDefinition, id: &str) -> Result<(), Diagnostic> {
    if let Some(quality) = quality_of(id) {
        may_edit(event)?;
        event.time_stretch.quality = quality;
    }
    Ok(())
}

fn quality_text(quality: TimeStretchQuality) -> &'static str {
    match quality {
        TimeStretchQuality::LowLatency => "low latency",
        TimeStretchQuality::Balanced => "balanced",
        TimeStretchQuality::HighQuality => "high quality",
    }
}

/// What the author should know: why the fields are away, what the runtime would
/// refuse, and why the strip is.
fn note_text(event: &AudioEventDefinition, strip: Option<String>) -> String {
    let lines = [
        may_edit(event).err().map(|refused| refused.message),
        Some(refusal(event)).filter(|reason| !reason.is_empty()),
        strip.map(|reason| format!("These markers stay in their rows: {reason}.")),
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

#[derive(Default)]
struct TimelinePanel {
    strip: MarkerStrip,
}

impl TimelinePanel {
    fn show(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        let timeline = &event.timeline;
        show_part(host, FIELDS, holds_voices(&event.instrument))?;
        host.set_text(MARKERS, &markers_text(&timeline.markers))?;
        host.set_text(REGIONS, &regions_text(&timeline.regions))?;
        host.set_text(LOOP, &loop_text(timeline.loop_region.as_ref()))?;
        host.set_text(ACTIONS, &actions_text(&timeline.actions))?;
        show_part(host, STRETCH, stretches(&event.instrument))?;
        show_part(host, QUALITIES, holds_voices(&event.instrument))?;
        host.set_text(TEMPO, &event.time_stretch.tempo.to_string())?;
        host.set_text(
            TRANSPOSE,
            &event.time_stretch.transpose_semitones.to_string(),
        )?;
        host.set_text(QUALITY, quality_text(event.time_stretch.quality))?;
        self.show_strip(host, &event)
    }

    /// Everything but the fields, which may be being typed into.
    fn show_strip(
        &mut self,
        host: &PanelHost<'_>,
        event: &AudioEventDefinition,
    ) -> Result<(), String> {
        let curve = holds_voices(&event.instrument)
            .then(|| marker_curve(event))
            .flatten();
        let refused = self.strip.show(curve)?;
        host.set_text(NOTE, &note_text(event, refused))?;
        self.strip.present(host.presentation)
    }

    /// One finished gesture is one journaled step, or the strip goes back to
    /// what the document still holds.
    fn commit(
        &mut self,
        host: &mut PanelHost<'_>,
        edit: CurveEdit<CurveShape>,
    ) -> Result<(), String> {
        host.document.clear_diagnostics();
        let mut event: AudioEventDefinition = host.document.read()?;
        let written = match write_points(&mut event, &edit.previous, &edit.points) {
            Ok(()) => host.document.write(edit.kind.label(), event)?,
            Err(reason) => {
                host.document.report(error("timeline.markers", reason));
                false
            }
        };
        if written {
            return self.show(host);
        }
        self.strip.restore(edit.previous)?;
        self.strip.present(host.presentation)
    }
}

impl AudioPanel for TimelinePanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        self.show(host)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if let Some(text) = action_text(&action)? {
            return match edit_event(host, |event| apply_text(event, id, &text))? {
                // A field keeps what is being typed into it.
                Some(event) => self.show_strip(host, &event),
                None => Ok(()),
            };
        }
        match self.strip.action(id, &action)? {
            CurveOutcome::Redraw => return self.strip.present(host.presentation),
            CurveOutcome::Edit(edit) => return self.commit(host, edit),
            CurveOutcome::Unrelated => {}
        }
        if action.event.what() == (UiEventId::Click, UiEventPhase::End) && quality_of(id).is_some()
        {
            host.document.clear_diagnostics();
            if edit_event(host, |event| apply_click(event, id))?.is_some() {
                return self.show(host);
            }
        }
        Ok(())
    }
}
