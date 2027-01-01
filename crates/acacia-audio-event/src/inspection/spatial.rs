//! Control-thread capture of listener zone eligibility, active reverb bus slots,
//! fades, retiring slots, winning room membership, and active portal routes.

use acacia_audio_clock::BeatClock;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioVoiceId};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_mixer_control::inspection::AudioBusInspection;
use acacia_audio_spatial::spatial::listeners::ListenerZoneFilter;
use acacia_audio_spatial::{AudioGeometryDimension, MAX_REVERB_BUSES};
use serde::{Deserialize, Serialize};

use crate::AudioEvents;

/// One eligible `AudioReverbSend` zone or room source contributing to a listener.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListenerReverbZoneContribution {
    pub dimension: AudioGeometryDimension,
    pub bus: AudioBusId,
    pub bus_name: String,
    pub bus_slot: usize,
    pub priority: i32,
    pub raw_weight: f32,
    pub normalized_weight: f32,
    pub level: f32,
    pub contribution: f32,
    pub blend_distance: f32,
    pub fade_seconds: f32,
    pub layers: u32,
    pub from_room: bool,
}

/// Prepared reverb send target level for one bus slot on a specific listener.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListenerReverbBusTarget {
    pub slot: usize,
    pub bus: AudioBusId,
    pub bus_name: String,
    pub target_level: f32,
}

/// Prepared listener zone evaluation and winning room state for one active listener slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListenerSpatialInspection {
    pub index: usize,
    pub enabled: bool,
    pub position: [f32; 3],
    pub dimension: AudioGeometryDimension,
    pub zone_layers: u32,
    pub winning_room: Option<String>,
    pub room_priority: Option<i32>,
    pub contributions: Vec<ListenerReverbZoneContribution>,
    pub bus_targets: Vec<ListenerReverbBusTarget>,
}

/// Status of one reverb return bus slot (`0..8`) in the mixer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReverbBusSlotInspection {
    pub slot: usize,
    pub bus: Option<AudioBusId>,
    pub bus_name: Option<String>,
    pub active: bool,
    pub retiring: bool,
    pub target_level: f32,
    pub current_level: f32,
    pub fade_active: bool,
    pub fade_seconds: f32,
    pub fade_elapsed_samples: u32,
    pub fade_duration_samples: u32,
    pub drain_frames: u32,
    pub active_voices: u32,
    pub retiring_voices: u32,
}

/// One authored portal in the live room graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoomPortalInspection {
    pub dimension: AudioGeometryDimension,
    pub name: String,
    pub front_room: Option<String>,
    pub back_room: Option<String>,
    pub openness: f32,
    pub active: bool,
}

/// One active acoustic route crossing portals between a voice and listener.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoomPortalRouteInspection {
    pub voice: AudioVoiceId,
    pub listener: usize,
    pub dimension: AudioGeometryDimension,
    pub source_room: Option<String>,
    pub listener_room: Option<String>,
    pub portals: Vec<String>,
    pub openness: f32,
    pub angle_degrees: f32,
    pub transmission_gain: f32,
}

/// Live spatial audio, listener zone reverb send, and room/portal inspection view.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SpatialInspection {
    pub listeners: Vec<ListenerSpatialInspection>,
    pub reverb_slots: Vec<ReverbBusSlotInspection>,
    pub portals: Vec<RoomPortalInspection>,
    pub portal_routes: Vec<RoomPortalRouteInspection>,
    pub issues: Vec<String>,
}

fn bus_name_for(buses: &[AudioBusInspection], id: AudioBusId) -> String {
    buses
        .iter()
        .find(|bus| bus.id == id)
        .map_or_else(|| format!("Bus {}", id.raw()), |bus| bus.path.clone())
}

pub(super) fn capture(
    audio: &AudioState,
    mixer: &AudioMixer,
    _events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<SpatialInspection> {
    let buses = mixer.inspect_buses();
    let listeners = audio.listeners();
    let prepared_reverb = audio.reverb_sends();
    let telemetry = mixer.render_resources().reverb_telemetry.read();
    let runtime_snapshot = audio.spatial_snapshot();
    let issues = audio.room_issues().to_vec();

    let mut inspected_listeners = Vec::new();
    for (slot, listener) in listeners.iter() {
        if !listener.enabled {
            continue;
        }
        let filter = listeners.zone_filter(slot);
        let eval = prepared_reverb.inspect_listener(slot, listener, filter);
        let room_entry = runtime_snapshot
            .listener_rooms
            .iter()
            .find(|entry| entry.listener == slot);
        let contributions = eval
            .contributions
            .into_iter()
            .map(|entry| ListenerReverbZoneContribution {
                dimension: entry.dimension,
                bus: entry.bus,
                bus_name: bus_name_for(&buses, entry.bus),
                bus_slot: entry.bus_slot,
                priority: entry.priority,
                raw_weight: entry.raw_weight,
                normalized_weight: entry.normalized_weight,
                level: entry.level,
                contribution: entry.contribution,
                blend_distance: entry.blend_distance,
                fade_seconds: entry.fade_seconds,
                layers: entry.layers,
                from_room: entry.from_room,
            })
            .collect();
        let bus_targets = prepared_reverb
            .buses()
            .iter()
            .enumerate()
            .filter_map(|(slot_idx, bus)| {
                let bus = (*bus)?;
                Some(ListenerReverbBusTarget {
                    slot: slot_idx,
                    bus,
                    bus_name: bus_name_for(&buses, bus),
                    target_level: eval.target_levels[slot_idx],
                })
            })
            .collect();
        inspected_listeners.push(ListenerSpatialInspection {
            index: slot,
            enabled: listener.enabled,
            position: listener.position.to_array(),
            dimension: filter.dimension,
            zone_layers: filter.layers,
            winning_room: room_entry.and_then(|entry| entry.room.clone()),
            room_priority: room_entry.and_then(|entry| entry.priority),
            contributions,
            bus_targets,
        });
    }

    let mut reverb_slots = Vec::new();
    for (slot, (&live, &configured)) in telemetry
        .iter()
        .zip(prepared_reverb.buses().iter())
        .enumerate()
        .take(MAX_REVERB_BUSES)
    {
        let bus = live.bus.or(configured);
        let active = live.active || configured.is_some();
        if bus.is_none() && !active && !live.retiring {
            continue;
        }
        let target_from_listeners = inspected_listeners
            .iter()
            .flat_map(|listener| listener.bus_targets.iter())
            .filter(|target| target.slot == slot)
            .map(|target| target.target_level)
            .fold(0.0f32, f32::max);
        reverb_slots.push(ReverbBusSlotInspection {
            slot,
            bus,
            bus_name: bus.map(|id| bus_name_for(&buses, id)),
            active,
            retiring: live.retiring,
            target_level: if live.active_voices > 0 {
                live.target_level
            } else {
                target_from_listeners.max(live.target_level)
            },
            current_level: live.current_level,
            fade_active: live.fade_active,
            fade_seconds: live.fade_seconds,
            fade_elapsed_samples: live.fade_elapsed_samples,
            fade_duration_samples: live.fade_duration_samples,
            drain_frames: live.drain_frames,
            active_voices: live.active_voices,
            retiring_voices: live.retiring_voices,
        });
    }

    let portals: Vec<RoomPortalInspection> = runtime_snapshot
        .portals
        .iter()
        .map(|portal| RoomPortalInspection {
            dimension: portal.dimension,
            name: portal.name.clone(),
            front_room: portal.front_room.clone(),
            back_room: portal.back_room.clone(),
            openness: portal.openness,
            active: portal.active,
        })
        .collect();
    let portal_routes: Vec<RoomPortalRouteInspection> = runtime_snapshot
        .routes
        .iter()
        .map(|route| RoomPortalRouteInspection {
            voice: route.voice,
            listener: route.listener,
            dimension: route.dimension,
            source_room: route.source_room.clone(),
            listener_room: route.listener_room.clone(),
            portals: route.portals.clone(),
            openness: route.openness,
            angle_degrees: route.angle_degrees,
            transmission_gain: route.transmission_gain,
        })
        .collect();

    let default_filter = ListenerZoneFilter::default();
    let has_custom_listener = listeners
        .iter()
        .any(|(slot, listener)| listener.enabled && (slot != 0 || listeners.zone_filter(slot) != default_filter));
    let has_active_contributions = inspected_listeners
        .iter()
        .any(|entry| entry.winning_room.is_some() || !entry.contributions.is_empty() || !entry.bus_targets.is_empty());

    if !has_custom_listener
        && !has_active_contributions
        && reverb_slots.is_empty()
        && portals.is_empty()
        && portal_routes.is_empty()
        && issues.is_empty()
    {
        return None;
    }

    Some(SpatialInspection {
        listeners: inspected_listeners,
        reverb_slots,
        portals,
        portal_routes,
        issues,
    })
}
