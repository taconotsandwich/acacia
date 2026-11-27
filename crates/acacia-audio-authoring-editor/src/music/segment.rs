//! Where a music segment is entered and left, and the grid local to it. A cue may
//! be typed in bars and beats of that grid; the document holds seconds, the same
//! seconds the runtime's grid puts that line on.

use acacia_audio::{AudioEventDefinition, Quantization};
use acacia_audio_event_model::{Timeline, tempo::SegmentCues, tempo::TimelineTempo};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text};

use super::fields::{
    double, edit_event, error, holds_voices, may_hold_timeline, refusal, show_part,
};

pub(super) const ENTRY: &str = "segment-entry";
pub(super) const EXIT: &str = "segment-exit";
pub(super) const BPM: &str = "segment-bpm";
pub(super) const BEATS_PER_BAR: &str = "segment-beats-per-bar";
pub(super) const BEAT_UNIT: &str = "segment-beat-unit";
pub(super) const OFFSET: &str = "segment-offset";
pub(super) const GRID_ON: &str = "segment-grid-on";
pub(super) const GRID_OFF: &str = "segment-grid-off";
const GRID: &str = "segment-grid";
const NOTE: &str = "segment-note";
const FIELDS: &str = "segment-part-fields";
const TEMPO: &str = "segment-part-tempo";
/// A beat and a bar are the same length at any tick rate.
const TICKS_PER_QUARTER_NOTE: u16 = 480;

acacia_editor_rs::package_asset!("music/segment.html");

audio_panel! {
    id: "acacia-audio.music.segment",
    title: "Segment",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/music/segment.html",
    landmark: ENTRY,
    order: 80,
    actions: &[ENTRY, EXIT, BPM, BEATS_PER_BAR, BEAT_UNIT, OFFSET, GRID_ON, GRID_OFF],
    make: || Box::new(SegmentPanel),
}

fn count(field: &str, text: &str) -> Result<u32, Diagnostic> {
    text.parse::<u32>()
        .ok()
        .filter(|count| *count > 0)
        .ok_or_else(|| error(field, format!("'{text}' does not count from one.")))
}

/// Where a bar and a beat of it sit, each counted from one. A bar alone or a beat
/// alone is the very sum the runtime makes for that line of its grid.
fn grid_seconds(tempo: &TimelineTempo, bar: u32, beat: u32) -> Option<f64> {
    let lines = |quantization: Quantization, count: u32| {
        let line = tempo.line_seconds(quantization, TICKS_PER_QUARTER_NOTE)?;
        Some(f64::from(count - 1) * line)
    };
    let seconds = tempo.offset_seconds
        + lines(Quantization::NextBar, bar)?
        + lines(Quantization::NextBeat, beat)?;
    seconds.is_finite().then_some(seconds)
}

/// A cue as typed: its seconds, or `bar <n>`, `beat <n>` or `bar <n> beat <m>` on
/// the local grid.
pub(super) fn parse_cue(
    field: &str,
    text: &str,
    tempo: Option<&TimelineTempo>,
) -> Result<f64, Diagnostic> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (bar, beat) = match words.as_slice() {
        [seconds] => return double(field, seconds),
        ["bar", bar] => (count(field, bar)?, 1),
        ["beat", beat] => (1, count(field, beat)?),
        ["bar", bar, "beat", beat] => (count(field, bar)?, count(field, beat)?),
        _ => {
            return Err(error(
                field,
                format!(
                    "'{}' is not seconds, bar <n>, beat <n> or bar <n> beat <m>.",
                    text.trim()
                ),
            ));
        }
    };
    let tempo = tempo.ok_or_else(|| {
        error(
            field,
            "Bars and beats count on a local grid: use one, or give seconds.",
        )
    })?;
    grid_seconds(tempo, bar, beat)
        .ok_or_else(|| error(field, "The local grid has no lines at this tempo."))
}

fn signature(field: &str, text: &str) -> Result<u8, Diagnostic> {
    text.trim()
        .parse::<u8>()
        .map_err(|_| error(field, format!("'{}' is not a whole number.", text.trim())))
}

/// A cue field. An empty cue is where the segment would be without one, and a
/// segment entered at its start and left at its end holds no cues.
fn write_cue(timeline: &mut Timeline, id: &str, text: &str) -> Result<(), Diagnostic> {
    let tempo = timeline.tempo.as_ref();
    let mut cues = timeline.cues.unwrap_or_default();
    let empty = text.trim().is_empty();
    if id == ENTRY {
        cues.entry_seconds = if empty {
            0.0
        } else {
            parse_cue("timeline.cues.entry_seconds", text, tempo)?
        };
    } else {
        cues.exit_seconds = if empty {
            None
        } else {
            Some(parse_cue("timeline.cues.exit_seconds", text, tempo)?)
        };
    }
    timeline.cues = (cues != SegmentCues::default()).then_some(cues);
    Ok(())
}

fn grid(event: &mut AudioEventDefinition) -> &mut TimelineTempo {
    event
        .timeline
        .tempo
        .get_or_insert_with(TimelineTempo::default)
}

/// The text of a field. What does not parse changes nothing.
pub(super) fn apply_text(
    event: &mut AudioEventDefinition,
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    may_hold_timeline(event)?;
    match id {
        ENTRY | EXIT => write_cue(&mut event.timeline, id, text)?,
        BPM => {
            let bpm = double("timeline.tempo.bpm", text)?;
            grid(event).bpm = bpm;
        }
        BEATS_PER_BAR => {
            let beats = signature("timeline.tempo.beats_per_bar", text)?;
            grid(event).beats_per_bar = beats;
        }
        BEAT_UNIT => {
            let unit = signature("timeline.tempo.beat_unit", text)?;
            grid(event).beat_unit = unit;
        }
        OFFSET => {
            let offset = double("timeline.tempo.offset_seconds", text)?;
            grid(event).offset_seconds = offset;
        }
        _ => {}
    }
    Ok(())
}

/// The press of a button. A cue stays in its seconds when the grid changes.
pub(super) fn apply_click(event: &mut AudioEventDefinition, id: &str) -> Result<(), Diagnostic> {
    may_hold_timeline(event)?;
    match id {
        GRID_ON => {
            grid(event);
        }
        GRID_OFF => event.timeline.tempo = None,
        _ => {}
    }
    Ok(())
}

/// How long the grid's lines are. The note says why an invalid tempo has none.
fn grid_text(tempo: Option<&TimelineTempo>) -> String {
    let Some(tempo) = tempo else {
        return "Quantized transitions follow the shared beat clock.".to_owned();
    };
    let line = |quantization: Quantization| {
        tempo
            .line_seconds(quantization, TICKS_PER_QUARTER_NOTE)
            .filter(|line| line.is_finite() && *line > 0.0)
    };
    match (line(Quantization::NextBeat), line(Quantization::NextBar)) {
        (Some(beat), Some(bar)) => format!(
            "A beat is {beat:.4} s and a bar {bar:.4} s, counted from {} s.",
            tempo.offset_seconds
        ),
        _ => String::new(),
    }
}

fn note_text(event: &AudioEventDefinition) -> String {
    let lines = [
        may_hold_timeline(event)
            .err()
            .map(|refused| refused.message),
        Some(refusal(event)).filter(|reason| !reason.is_empty()),
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// Everything but the fields, which may be being typed into.
fn show_readouts(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
    host.set_text(GRID, &grid_text(event.timeline.tempo.as_ref()))?;
    host.set_text(NOTE, &note_text(event))
}

struct SegmentPanel;

impl AudioPanel for SegmentPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        let timeline = &event.timeline;
        show_part(host, FIELDS, holds_voices(&event.instrument))?;
        let cues = timeline.cues.unwrap_or_default();
        host.set_text(ENTRY, &cues.entry_seconds.to_string())?;
        let exit = cues.exit_seconds.map(|exit| exit.to_string());
        host.set_text(EXIT, exit.as_deref().unwrap_or_default())?;
        show_part(host, GRID_ON, timeline.tempo.is_none())?;
        show_part(host, TEMPO, timeline.tempo.is_some())?;
        let tempo = timeline.tempo.unwrap_or_default();
        host.set_text(BPM, &tempo.bpm.to_string())?;
        host.set_text(BEATS_PER_BAR, &tempo.beats_per_bar.to_string())?;
        host.set_text(BEAT_UNIT, &tempo.beat_unit.to_string())?;
        host.set_text(OFFSET, &tempo.offset_seconds.to_string())?;
        show_readouts(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if let Some(text) = action_text(&action)? {
            return match edit_event(host, |event| apply_text(event, id, &text))? {
                // A field keeps what is being typed into it.
                Some(event) => show_readouts(host, &event),
                None => Ok(()),
            };
        }
        if action.event.what() == (UiEventId::Click, UiEventPhase::End)
            && matches!(id, GRID_ON | GRID_OFF)
        {
            host.document.clear_diagnostics();
            if edit_event(host, |event| apply_click(event, id))?.is_some() {
                return self.present(host);
            }
        }
        Ok(())
    }
}
