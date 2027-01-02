//! A look at the game's audio as the document shows it. Each list has a fixed
//! most rows, however much the game is doing, and says how many it left out.

use acacia_audio::engine::RawId as _;
use std::fmt::Write;

use acacia_audio::{
    AudioBusInspection, AudioDiagnosticsSnapshot, AudioEffectInspection, AudioInspection, AudioVoiceInspection,
};
use acacia_audio_mixer_control::control::AudioEffectLoadState;

/// The most rows of a list.
pub const MAX_ROWS: usize = 32;

/// The time a block has to render in, from the render's own two measures of
/// itself: its average in time and its average as a part of its output.
pub fn block_budget_micros(diagnostics: &AudioDiagnosticsSnapshot) -> Option<f64> {
    (diagnostics.render_avg_micros > 0 && diagnostics.render_avg_percent > 0.0)
        .then(|| diagnostics.render_avg_micros as f64 * 100.0 / diagnostics.render_avg_percent)
}

/// A time as a part of the block's budget, when the budget is known.
pub fn share(micros: u64, budget: Option<f64>) -> String {
    budget.map_or_else(
        || "--".to_owned(),
        |budget| format!("{:.1}%", micros as f64 * 100.0 / budget),
    )
}

/// Bytes, in the unit that reads best.
pub fn bytes(value: u64) -> String {
    const KIB: u64 = 1024;
    match value {
        value if value < KIB => format!("{value} B"),
        value if value < KIB * KIB => format!("{:.1} KiB", value as f64 / KIB as f64),
        value if value < KIB * KIB * KIB => {
            format!("{:.1} MiB", value as f64 / (KIB * KIB) as f64)
        }
        value => format!("{:.2} GiB", value as f64 / (KIB * KIB * KIB) as f64),
    }
}

/// Rows up to the most a list shows, with a line for those left out.
fn rows(total: usize, what: &str, shown: impl Iterator<Item = String>) -> String {
    let mut text = String::new();
    for row in shown.take(MAX_ROWS) {
        let _ = writeln!(text, "{row}");
    }
    if total > MAX_ROWS {
        let _ = writeln!(text, "and {} more {what}", total - MAX_ROWS);
    }
    text.truncate(text.trim_end().len());
    text
}

pub fn summary_text(snapshot: &AudioInspection) -> String {
    let events = snapshot.events.as_ref().map_or(0, |events| events.instances.len());
    format!(
        "{} voices, {events} events, {} buses at {} Hz. {}Played {:.2} s. Master {:.2}. Output latency {} frames.",
        snapshot.voices.len(),
        snapshot.buses.len(),
        snapshot.sample_rate,
        if snapshot.paused { "Paused. " } else { "" },
        snapshot.dsp_sample as f64 / f64::from(snapshot.sample_rate.max(1)),
        snapshot.master_volume,
        snapshot.output_latency_frames,
    )
}

pub fn render_text(diagnostics: &AudioDiagnosticsSnapshot) -> String {
    format!(
        "Render {:.1}% of the block on average, {:.1}% at most ({} us, {} us).\nStreams {} us on average, {} us at most (work {} us, disk {} us). Disk {} calls, {}.",
        diagnostics.render_avg_percent,
        diagnostics.render_max_percent,
        diagnostics.render_avg_micros,
        diagnostics.render_max_micros,
        diagnostics.stream_avg_micros,
        diagnostics.stream_max_micros,
        diagnostics.stream_processing_avg_micros,
        diagnostics.stream_io_avg_micros,
        diagnostics.stream_io_calls,
        bytes(diagnostics.stream_io_bytes),
    )
}

pub fn memory_text(snapshot: &AudioInspection) -> String {
    let memory = &snapshot.sample_memory;
    let of_limit = (memory.limit_bytes > 0).then(|| {
        format!(
            " of {} ({:.1}%)",
            bytes(memory.limit_bytes),
            memory.resident_bytes() as f64 * 100.0 / memory.limit_bytes as f64
        )
    });
    format!(
        "Samples {}{} (PCM {}, encoded {}). Highest {}. Refused {} allocations.",
        bytes(memory.resident_bytes()),
        of_limit.unwrap_or_default(),
        bytes(memory.pcm_bytes),
        bytes(memory.encoded_bytes),
        bytes(memory.peak_bytes),
        memory.rejected_allocations,
    )
}

/// What one voice's effects cost it, on average, per block.
fn voice_cost(voice: &AudioVoiceInspection) -> u64 {
    voice.effects.iter().map(|effect| effect.cost.avg_micros).sum()
}

pub fn voice_row(snapshot: &AudioInspection, voice: &AudioVoiceInspection, budget: Option<f64>) -> String {
    let bus = snapshot
        .buses
        .iter()
        .find(|bus| bus.id == voice.bus)
        .map_or("a bus that is gone", |bus| bus.path.as_str());
    let cost = voice_cost(voice);
    format!(
        "Voice {} on {bus}: {:?}, {:.2} s, volume {:.2}, rate {:.2}, priority {}, {} effects, {cost} us ({})",
        voice.id.raw(),
        voice.status.state,
        voice.position_seconds,
        voice.volume,
        voice.playback_rate,
        voice.priority,
        voice.effects.len(),
        share(cost, budget),
    )
}

/// The voices, the costliest first: those are the ones worth seeing.
pub fn voices_text(snapshot: &AudioInspection, budget: Option<f64>) -> String {
    let mut voices: Vec<&AudioVoiceInspection> = snapshot.voices.iter().collect();
    voices.sort_by_key(|voice| (std::cmp::Reverse(voice_cost(voice)), voice.id));
    rows(
        voices.len(),
        "voices",
        voices.into_iter().map(|voice| voice_row(snapshot, voice, budget)),
    )
}

pub fn events_text(snapshot: &AudioInspection) -> String {
    let Some(events) = &snapshot.events else {
        return "The game runs no events.".to_owned();
    };
    if events.instances.is_empty() {
        return "The game runs no events.".to_owned();
    }
    rows(
        events.instances.len(),
        "events",
        events.instances.iter().map(|event| {
            let error = event
                .error
                .as_ref()
                .map_or_else(String::new, |error| format!(", failed: {error}"));
            format!(
                "Event {} {} on {}: {:?}, at {:.2} s, {} voices, {} leaving, {} parameters{error}",
                event.id.raw(),
                event.name,
                event.bus,
                event.state,
                event.timeline_position,
                event.voices.len(),
                event.retiring_voices.len(),
                event.parameters.len(),
            )
        }),
    )
}

pub fn bus_row(bus: &AudioBusInspection, budget: Option<f64>) -> String {
    let mut flags = String::new();
    for (on, name) in [(bus.muted, " muted"), (bus.soloed, " soloed"), (bus.paused, " paused")] {
        if on {
            flags.push_str(name);
        }
    }
    format!(
        "{}{flags}: peak {:.3}, RMS {:.3}, volume {:.2}, own {} us ({}), with children {} us ({}), at most {} us, {} effects",
        bus.path,
        bus.meter.peak_level(),
        bus.meter.rms_level(),
        bus.volume,
        bus.cost.exclusive.avg_micros,
        share(bus.cost.exclusive.avg_micros, budget),
        bus.cost.inclusive.avg_micros,
        share(bus.cost.inclusive.avg_micros, budget),
        bus.cost.inclusive.max_micros,
        bus.effects.len(),
    )
}

pub fn buses_text(snapshot: &AudioInspection, budget: Option<f64>) -> String {
    rows(
        snapshot.buses.len(),
        "buses",
        snapshot.buses.iter().map(|bus| bus_row(bus, budget)),
    )
}

fn effect_row(owner: &str, effect: &AudioEffectInspection, budget: Option<f64>) -> String {
    let state = match &effect.load_state {
        AudioEffectLoadState::Ready => String::new(),
        AudioEffectLoadState::NeedsImpulse => ", needs an impulse".to_owned(),
        AudioEffectLoadState::Loading => ", loading".to_owned(),
        AudioEffectLoadState::Failed(reason) => format!(", failed: {reason}"),
        _ => String::new(),
    };
    format!(
        "{owner} {:?}{}: {} us ({}), at most {} us, latency {} frames{state}",
        effect.kind,
        if effect.bypass { " bypassed" } else { "" },
        effect.cost.avg_micros,
        share(effect.cost.avg_micros, budget),
        effect.cost.max_micros,
        effect.latency_frames,
    )
}

/// Every effect in the game, the costliest first.
pub fn effects_text(snapshot: &AudioInspection, budget: Option<f64>) -> String {
    let mut effects: Vec<(String, &AudioEffectInspection)> = snapshot
        .buses
        .iter()
        .flat_map(|bus| bus.effects.iter().map(|effect| (bus.path.clone(), effect)))
        .chain(snapshot.voices.iter().flat_map(|voice| {
            voice
                .effects
                .iter()
                .map(|effect| (format!("Voice {}", voice.id.raw()), effect))
        }))
        .collect();
    effects.sort_by_key(|(_, effect)| std::cmp::Reverse(effect.cost.avg_micros));
    rows(
        effects.len(),
        "effects",
        effects.iter().map(|(owner, effect)| effect_row(owner, effect, budget)),
    )
}

pub fn banks_text(snapshot: &AudioInspection) -> String {
    rows(
        snapshot.banks.len(),
        "banks",
        snapshot.banks.iter().map(|bank| {
            format!(
                "{}: {} assets, {} leases{}{}",
                bank.name,
                bank.asset_count,
                bank.residency_leases,
                if bank.pinned { ", pinned" } else { "" },
                if bank.unloading { ", unloading" } else { "" },
            )
        }),
    )
}

pub fn spatial_text(snapshot: &AudioInspection) -> String {
    let listeners = super::super::voice_graph::show::listeners_text(snapshot);
    let sends = super::super::voice_graph::show::reverb_sends_text(snapshot);
    format!("{listeners}\n{sends}")
}
