//! A look at the mix as the document shows it, one voice's way out at a time.
//! However much the game is doing, the text has a fixed most rows and says how
//! many voices it left out.

use acacia_audio::engine::RawId as _;
use std::fmt::Write;

use acacia_audio::AudioGeometryDimension;
use acacia_audio::spatial::paths::VoicePath;
use acacia_audio::{
    AudioInspection, AudioVoiceId, BusHdrInspection, ListenerSpatialInspection, MixInspection, ReverbBusSlotInspection,
    VoiceContributionInspection,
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
        .map_or_else(|| format!("Bus {}", window.bus.raw()), |bus| bus.path.clone())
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
fn voice_rows(snapshot: &AudioInspection, mix: &MixInspection, voice: &VoiceContributionInspection) -> Vec<String> {
    let mut rows = vec![format!(
        "Voice {}: gain {}, peak {}, RMS {}",
        voice.voice.raw(),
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
        let window = mix.hdr.iter().find(|window| bus_named(snapshot, window) == *bus);
        rows.push(match window {
            Some(window) => format!("  Through {bus}: {}", window_text(window)),
            None => format!("  Through {bus}"),
        });
    }
    rows
}

/// The voices the view is after, from the first, up to the most rows. A voice
/// comes whole or not at all.
pub fn voices_text(snapshot: &AudioInspection, only: Option<AudioVoiceId>) -> String {
    let Some(mix) = &snapshot.mix else {
        return NOT_SOUNDING.to_owned();
    };
    let chosen: Vec<_> = mix
        .voices
        .iter()
        .filter(|voice| only.is_none_or(|only| voice.voice == only))
        .collect();
    if let (Some(only), true) = (only, chosen.is_empty()) {
        return format!("Voice {} is not sounding.", only.raw());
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

fn dimension_label(dimension: AudioGeometryDimension) -> &'static str {
    match dimension {
        AudioGeometryDimension::TwoD => "2D",
        AudioGeometryDimension::ThreeD => "3D",
    }
}

fn listener_rows(listener: &ListenerSpatialInspection) -> Vec<String> {
    let room_text = match (&listener.winning_room, listener.room_priority) {
        (Some(room), Some(priority)) => format!("room '{room}' (priority {priority})"),
        (Some(room), None) => format!("room '{room}'"),
        (None, _) => "outdoors".to_owned(),
    };
    let mut rows = vec![format!(
        "Listener {}: {} at [{:.2}, {:.2}, {:.2}], layers {:#x}, {room_text}",
        listener.index,
        dimension_label(listener.dimension),
        listener.position[0],
        listener.position[1],
        listener.position[2],
        listener.zone_layers,
    )];
    for contribution in &listener.contributions {
        let origin = if contribution.from_room { "Room" } else { "Zone" };
        rows.push(format!(
            concat!(
                "  {} send -> {} (slot {}): target {:.2}, level {:.2}, ",
                "weight {:.2} (raw {:.2}), fade {:.2}s, blend {:.2}, layers {:#x}",
            ),
            origin,
            contribution.bus_name,
            contribution.bus_slot,
            contribution.contribution,
            contribution.level,
            contribution.normalized_weight,
            contribution.raw_weight,
            contribution.fade_seconds,
            contribution.blend_distance,
            contribution.layers,
        ));
    }
    for target in &listener.bus_targets {
        rows.push(format!(
            "  Slot {} ({}) target {:.2}",
            target.slot, target.bus_name, target.target_level
        ));
    }
    rows
}

/// Active audio listeners, their dimension/zone layers, winning room, and eligible sends.
pub fn listeners_text(snapshot: &AudioInspection) -> String {
    if let Some(spatial) = &snapshot.spatial
        && !spatial.listeners.is_empty()
    {
        let mut lines = Vec::new();
        for listener in &spatial.listeners {
            if lines.len() >= MAX_ROWS {
                break;
            }
            lines.extend(listener_rows(listener));
        }
        return lines.join("\n");
    }
    if snapshot.listeners.is_empty() {
        return "No active audio listener.".to_owned();
    }
    snapshot
        .listeners
        .iter()
        .filter(|entry| entry.listener.enabled)
        .map(|entry| {
            let pos = entry.listener.position;
            format!(
                "Listener {}: 3D at [{:.2}, {:.2}, {:.2}], layers 0xffffffff, outdoors",
                entry.index, pos.x, pos.y, pos.z,
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn reverb_slot_row(slot: &ReverbBusSlotInspection) -> String {
    let bus_label = slot
        .bus_name
        .as_deref()
        .map(str::to_owned)
        .or_else(|| slot.bus.map(|id| format!("Bus {}", id.raw())))
        .unwrap_or_else(|| "Unmapped".to_owned());
    let state = if slot.retiring {
        format!(
            "retiring (voices {}, drain {} frames)",
            slot.retiring_voices, slot.drain_frames
        )
    } else if slot.fade_active {
        format!(
            "active, fading ({}/{} samples, {:.2}s)",
            slot.fade_elapsed_samples, slot.fade_duration_samples, slot.fade_seconds
        )
    } else {
        format!("active (voices {})", slot.active_voices)
    };
    format!(
        "Slot {} -> {bus_label}: {state} | target {:.2}, current {:.2}",
        slot.slot, slot.target_level, slot.current_level
    )
}

/// Reverb return bus slots (`<= 8`), live fades, retiring slots, portals, and issues.
pub fn reverb_sends_text(snapshot: &AudioInspection) -> String {
    let Some(spatial) = &snapshot.spatial else {
        return "No active reverb sends or rooms.".to_owned();
    };
    let mut lines = Vec::new();
    for slot in &spatial.reverb_slots {
        lines.push(reverb_slot_row(slot));
    }
    for portal in &spatial.portals {
        let front = portal.front_room.as_deref().unwrap_or("outdoors");
        let back = portal.back_room.as_deref().unwrap_or("outdoors");
        let status = if portal.active { "active" } else { "closed" };
        lines.push(format!(
            "Portal '{}' [{}]: {front} <-> {back}, open {:.2} ({status})",
            portal.name,
            dimension_label(portal.dimension),
            portal.openness
        ));
    }
    for route in &spatial.portal_routes {
        let src = route.source_room.as_deref().unwrap_or("outdoors");
        let dst = route.listener_room.as_deref().unwrap_or("outdoors");
        lines.push(format!(
            concat!(
                "Portal route Voice {} -> Listener {} [{}]: ",
                "{} -> {} via [{}], open {:.2}, angle {:.1} deg, gain {:.2}",
            ),
            route.voice.raw(),
            route.listener,
            dimension_label(route.dimension),
            src,
            dst,
            route.portals.join(", "),
            route.openness,
            route.angle.to_degrees(),
            route.transmission_gain,
        ));
    }
    for issue in &spatial.issues {
        lines.push(format!("Issue: {issue}"));
    }
    if lines.is_empty() {
        return "No active reverb sends or rooms.".to_owned();
    }
    lines.join("\n")
}
