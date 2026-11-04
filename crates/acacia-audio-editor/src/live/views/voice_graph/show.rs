//! A look at the mix as the document shows it, one voice's way out at a time.
//! However much the game is doing, the text has a fixed most rows and says how
//! many voices it left out.

use std::fmt::Write;

use acacia_audio::spatial::paths::VoicePath;
use acacia_audio::{
    AudioInspection, BusHdrInspection, MixInspection, VoiceContributionInspection, VoiceId,
};

use crate::live::views::analysis::Units;

/// The most rows of the voices' text.
pub const MAX_ROWS: usize = 64;
const NOT_SOUNDING: &str = "No voice is putting sound into the mix.";

fn level(value: f32) -> String {
    Units::Decibels.level(value)
}

fn window_text(window: &BusHdrInspection) -> String {
    format!(
        "window at {:.1} dB, {:.1}:1, lowering {:.1} dB",
        window.threshold_db, window.ratio, window.reduction_db
    )
}

fn bus_named(snapshot: &AudioInspection, window: &BusHdrInspection) -> String {
    snapshot
        .buses
        .iter()
        .find(|bus| bus.id == window.bus)
        .map_or_else(|| format!("Bus {}", window.bus.0), |bus| bus.path.clone())
}

/// Every window of the game, and what each is doing now.
pub fn windows_text(snapshot: &AudioInspection) -> String {
    let windows = snapshot.mix.as_ref().map_or(&[][..], |mix| &mix.hdr);
    if windows.is_empty() {
        return "No bus has a window.".to_owned();
    }
    windows
        .iter()
        .map(|window| format!("{}: {}", bus_named(snapshot, window), window_text(window)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn route_row(path: &VoicePath) -> String {
    format!(
        "open {:.2}, heard {:.2} away from the source, occlusion {:.2}, obstruction {:.2}",
        path.gain,
        path.offset.length(),
        path.occlusion.occlusion,
        path.occlusion.obstruction,
    )
}

/// What shapes one voice, from where it starts to where it leaves the mix.
fn voice_rows(
    snapshot: &AudioInspection,
    mix: &MixInspection,
    voice: &VoiceContributionInspection,
) -> Vec<String> {
    let mut rows = vec![format!(
        "Voice {}: gain {}, peak {}, RMS {}",
        voice.voice.0,
        level(voice.rendered_gain),
        level(voice.peak),
        level(voice.rms),
    )];
    for path in &voice.paths {
        rows.push(format!(
            "  Room route to listener {}: {}",
            path.listener + 1,
            route_row(&path.path)
        ));
    }
    let taps = snapshot
        .reflect
        .iter()
        .flat_map(|reflect| &reflect.voices)
        .filter(|reflections| reflections.voice == voice.voice)
        .flat_map(|reflections| &reflections.taps);
    for tap in taps {
        rows.push(format!(
            "  Reflection {} to listener {}: {:.1} ms later, {}",
            tap.id,
            tap.listener + 1,
            f64::from(tap.delay_frames) * 1000.0 / f64::from(snapshot.sample_rate.max(1)),
            route_row(&tap.path)
        ));
    }
    for bus in &voice.bus_path {
        let window = mix
            .hdr
            .iter()
            .find(|window| bus_named(snapshot, window) == *bus);
        rows.push(match window {
            Some(window) => format!("  Through {bus}: {}", window_text(window)),
            None => format!("  Through {bus}"),
        });
    }
    rows
}

/// The voices the view is after, from the first, up to the most rows. A voice
/// comes whole or not at all.
pub fn voices_text(snapshot: &AudioInspection, only: Option<VoiceId>) -> String {
    let Some(mix) = &snapshot.mix else {
        return NOT_SOUNDING.to_owned();
    };
    let chosen: Vec<_> = mix
        .voices
        .iter()
        .filter(|voice| only.is_none_or(|only| voice.voice == only))
        .collect();
    if let (Some(only), true) = (only, chosen.is_empty()) {
        return format!("Voice {} is not sounding.", only.0);
    }
    if chosen.is_empty() {
        return NOT_SOUNDING.to_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut shown = 0;
    for voice in &chosen {
        let rows = voice_rows(snapshot, mix, voice);
        if lines.len() + rows.len() > MAX_ROWS {
            break;
        }
        lines.extend(rows);
        shown += 1;
    }
    let mut text = lines.join("\n");
    if shown < chosen.len() {
        let _ = write!(text, "\n{} more voices not shown.", chosen.len() - shown);
    }
    text
}
