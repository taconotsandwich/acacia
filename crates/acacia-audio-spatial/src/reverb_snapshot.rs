use std::collections::HashMap;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::sync::Arc;

use acacia_audio_core::{AudioBusId, AudioError};
use acacia_core::Entity;
use serde::{Deserialize, Serialize};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::AudioGeometryDimension;
use crate::AudioRoom;
use crate::reverb_send::{AudioReverbSend, AudioZoneBindings, MAX_LISTENER_MASK, MAX_REVERB_BUSES, invalid_send};
use crate::spatial::listeners::{ListenerSet, MAX_LISTENERS};

#[cfg(feature = "dimension-2d")]
use acacia_zone::{PlacedZone2D, ZoneGeometry2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
use acacia_zone::{PlacedZone3D, ZoneGeometry3D, ZoneSnapshot3D};

/// Maximum parry internal traversal depth supported without spilling inline stack.
pub const MAX_PARRY_STACK_DEPTH: u32 = 32;

/// Evaluated per-listener, per-bus reverb send levels and transition times for one audio block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneMix {
    pub buses: [Option<AudioBusId>; MAX_REVERB_BUSES],
    pub levels: [[f64; MAX_REVERB_BUSES]; MAX_LISTENERS],
    pub fades: [Option<f32>; MAX_REVERB_BUSES],
}

impl Default for ZoneMix {
    fn default() -> Self {
        Self {
            buses: [None; MAX_REVERB_BUSES],
            levels: [[0.0; MAX_REVERB_BUSES]; MAX_LISTENERS],
            fades: [None; MAX_REVERB_BUSES],
        }
    }
}

/// Numeric send parameters shared by soft regions and hard-containment rooms.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RecordedAudioSendPayload {
    pub bus: AudioBusId,
    pub layers: u32,
    pub listener_mask: u8,
    pub weight: f32,
    pub blend_distance: f32,
    pub level: f32,
    pub fade_seconds: f32,
}

impl RecordedAudioSendPayload {
    pub fn validate(&self) -> Result<(), AudioError> {
        if u32::from(self.listener_mask) > MAX_LISTENER_MASK {
            return Err(invalid_send("listener_mask cannot exceed 8 listener bits"));
        }
        if !self.weight.is_finite() || !(0.0..=1.0).contains(&self.weight) {
            return Err(invalid_send("zone weight must be finite and in 0..=1"));
        }
        if !self.blend_distance.is_finite() || self.blend_distance < 0.0 {
            return Err(invalid_send("blend_distance must be finite and non-negative"));
        }
        if !self.level.is_finite() || self.level < 0.0 {
            return Err(invalid_send("level must be finite and non-negative"));
        }
        if !self.fade_seconds.is_finite() || !(0.0..=60.0).contains(&self.fade_seconds) {
            return Err(invalid_send("fade_seconds must be finite and in 0..=60"));
        }
        Ok(())
    }
}

#[cfg(feature = "dimension-2d")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedAudioSoftSend2D {
    pub priority: i32,
    pub geometry: PlacedZone2D,
    pub send: RecordedAudioSendPayload,
}

#[cfg(feature = "dimension-2d")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedAudioRoomSend2D {
    pub priority: i32,
    pub geometry: PlacedZone2D,
    pub send: Option<RecordedAudioSendPayload>,
}

#[cfg(feature = "dimension-3d")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedAudioSoftSend3D {
    pub priority: i32,
    pub geometry: PlacedZone3D,
    pub send: RecordedAudioSendPayload,
}

#[cfg(feature = "dimension-3d")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedAudioRoomSend3D {
    pub priority: i32,
    pub geometry: PlacedZone3D,
    pub send: Option<RecordedAudioSendPayload>,
}

/// Serializable snapshot of compiled per-dimension audio reverb send profiles.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordedAudioReverbZones {
    pub buses: [Option<AudioBusId>; MAX_REVERB_BUSES],
    #[cfg(feature = "dimension-2d")]
    pub soft_2d: Vec<RecordedAudioSoftSend2D>,
    #[cfg(feature = "dimension-2d")]
    pub rooms_2d: Vec<RecordedAudioRoomSend2D>,
    #[cfg(feature = "dimension-3d")]
    pub soft_3d: Vec<RecordedAudioSoftSend3D>,
    #[cfg(feature = "dimension-3d")]
    pub rooms_3d: Vec<RecordedAudioRoomSend3D>,
}

impl RecordedAudioReverbZones {
    pub fn validate(&self) -> Result<(), AudioError> {
        #[cfg_attr(not(any(feature = "dimension-2d", feature = "dimension-3d")), allow(unused_mut))]
        let mut active_buses: Vec<AudioBusId> = Vec::new();
        let _ = &mut active_buses;
        for (slot_idx, slot) in self.buses.iter().enumerate() {
            if let Some(bus) = slot
                && self.buses[..slot_idx].contains(&Some(*bus))
            {
                return Err(invalid_send("duplicate reverb bus slot"));
            }
        }
        #[cfg(feature = "dimension-2d")]
        {
            for row in &self.soft_2d {
                row.send.validate()?;
                row.geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 2D zone geometry"))
                    .and_then(|geom| check_2d_depth(&geom))?;
                collect_bus(&mut active_buses, &self.buses, row.send.bus)?;
            }
            for row in &self.rooms_2d {
                let geom = row
                    .geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 2D room geometry"))?;
                if geom.is_global() {
                    return Err(invalid_send("room geometry cannot be Global"));
                }
                check_2d_depth(&geom)?;
                if let Some(send) = &row.send {
                    send.validate()?;
                    if send.blend_distance != 0.0 {
                        return Err(invalid_send("room send blend_distance must be zero"));
                    }
                    collect_bus(&mut active_buses, &self.buses, send.bus)?;
                }
            }
        }
        #[cfg(feature = "dimension-3d")]
        {
            for row in &self.soft_3d {
                row.send.validate()?;
                row.geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 3D zone geometry"))
                    .and_then(|geom| check_3d_depth(&geom))?;
                collect_bus(&mut active_buses, &self.buses, row.send.bus)?;
            }
            for row in &self.rooms_3d {
                let geom = row
                    .geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 3D room geometry"))?;
                if geom.is_global() {
                    return Err(invalid_send("room geometry cannot be Global"));
                }
                check_3d_depth(&geom)?;
                if let Some(send) = &row.send {
                    send.validate()?;
                    if send.blend_distance != 0.0 {
                        return Err(invalid_send("room send blend_distance must be zero"));
                    }
                    collect_bus(&mut active_buses, &self.buses, send.bus)?;
                }
            }
        }
        Ok(())
    }

    pub fn into_prepared(self) -> Result<PreparedAudioReverbZones, AudioError> {
        self.validate()?;
        PreparedAudioReverbZones::from_recorded(self)
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn collect_bus(
    active: &mut Vec<AudioBusId>,
    slots: &[Option<AudioBusId>; MAX_REVERB_BUSES],
    bus: AudioBusId,
) -> Result<(), AudioError> {
    if !slots.contains(&Some(bus)) {
        return Err(invalid_send("reverb send references an unmapped bus slot"));
    }
    if !active.contains(&bus) {
        if active.len() >= MAX_REVERB_BUSES {
            return Err(invalid_send("at most eight reverb buses can be active"));
        }
        active.push(bus);
    }
    Ok(())
}

#[cfg(feature = "dimension-2d")]
fn check_2d_depth(geom: &ZoneGeometry2D) -> Result<(), AudioError> {
    if geom.internal_traversal_depth() > MAX_PARRY_STACK_DEPTH {
        return Err(invalid_send("2D zone geometry exceeds RT traversal stack depth"));
    }
    Ok(())
}

#[cfg(feature = "dimension-3d")]
fn check_3d_depth(geom: &ZoneGeometry3D) -> Result<(), AudioError> {
    if geom.internal_traversal_depth() > MAX_PARRY_STACK_DEPTH {
        return Err(invalid_send("3D zone geometry exceeds RT traversal stack depth"));
    }
    Ok(())
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, Copy)]
struct PreparedPayload {
    bus_slot: u8,
    layers: u32,
    listener_mask: u8,
    weight: f32,
    blend_distance: f32,
    level: f32,
    fade_seconds: f32,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone)]
struct PreparedSoftRow<G> {
    priority: i32,
    geometry: Option<Arc<G>>,
    payload: PreparedPayload,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone)]
struct PreparedRoomRow<G> {
    priority: i32,
    geometry: Arc<G>,
    payload: Option<PreparedPayload>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone)]
pub(crate) struct PreparedDimension<G> {
    soft: Box<[PreparedSoftRow<G>]>,
    rooms: Box<[PreparedRoomRow<G>]>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<G> Default for PreparedDimension<G> {
    fn default() -> Self {
        Self {
            soft: Box::default(),
            rooms: Box::default(),
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NormalizedItem {
    pub(crate) priority: i32,
    pub(crate) factor: f64,
    pub(crate) bus_slot: u8,
    pub(crate) level: f32,
    pub(crate) fade_seconds: f32,
    pub(crate) blend_distance: f32,
    pub(crate) layers: u32,
    pub(crate) listener_mask: u8,
    pub(crate) from_room: bool,
}

/// Real-time-safe prepared audio reverb send snapshot evaluated per audio callback block.
#[derive(Debug, Clone)]
pub struct PreparedAudioReverbZones {
    pub(crate) buses: [Option<AudioBusId>; MAX_REVERB_BUSES],
    #[cfg(feature = "dimension-2d")]
    pub(crate) dim_2d: PreparedDimension<ZoneGeometry2D>,
    #[cfg(feature = "dimension-3d")]
    pub(crate) dim_3d: PreparedDimension<ZoneGeometry3D>,
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) scratch: Box<[NormalizedItem]>,
    recorded: RecordedAudioReverbZones,
}

impl Default for PreparedAudioReverbZones {
    fn default() -> Self {
        Self {
            buses: [None; MAX_REVERB_BUSES],
            #[cfg(feature = "dimension-2d")]
            dim_2d: PreparedDimension::default(),
            #[cfg(feature = "dimension-3d")]
            dim_3d: PreparedDimension::default(),
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            scratch: Box::default(),
            recorded: RecordedAudioReverbZones::default(),
        }
    }
}

/// Compile zone snapshots and active room tags into an immutable RT-safe reverb snapshot.
#[allow(clippy::too_many_arguments)]
pub fn compile_audio_reverb_zones(
    previous: &PreparedAudioReverbZones,
    bindings: &AudioZoneBindings,
    #[cfg(feature = "dimension-2d")] snapshot_2d: Option<&ZoneSnapshot2D>,
    #[cfg(feature = "dimension-3d")] snapshot_3d: Option<&ZoneSnapshot3D>,
    room_entities: &HashMap<Entity, &AudioRoom>,
    mut resolve_bus: impl FnMut(&str) -> Option<AudioBusId>,
) -> Result<PreparedAudioReverbZones, AudioError> {
    let mut bus_ids: Vec<AudioBusId> = Vec::new();
    #[allow(unused_variables, unused_mut)]
    let mut resolve_bus_checked = |send: &AudioReverbSend| -> Result<AudioBusId, AudioError> {
        send.validate_for_playback()?;
        let bus_id = resolve_bus(send.bus.value.trim()).ok_or_else(|| invalid_send("unknown audio bus name"))?;
        if !bus_ids.contains(&bus_id) {
            if bus_ids.len() >= MAX_REVERB_BUSES {
                return Err(invalid_send("at most eight reverb buses can be active"));
            }
            bus_ids.push(bus_id);
        }
        Ok(bus_id)
    };

    #[cfg(feature = "dimension-2d")]
    let (soft_2d, rooms_2d) = if let Some(snap) = snapshot_2d {
        collect_2d_rows(snap, bindings, room_entities, &mut resolve_bus_checked)?
    } else {
        (Vec::new(), Vec::new())
    };
    #[cfg(feature = "dimension-3d")]
    let (soft_3d, rooms_3d) = if let Some(snap) = snapshot_3d {
        collect_3d_rows(snap, bindings, room_entities, &mut resolve_bus_checked)?
    } else {
        (Vec::new(), Vec::new())
    };

    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let _ = (bindings, room_entities, &mut resolve_bus_checked);

    let buses = assign_bus_slots(&previous.buses, &bus_ids)?;
    let recorded = RecordedAudioReverbZones {
        buses,
        #[cfg(feature = "dimension-2d")]
        soft_2d,
        #[cfg(feature = "dimension-2d")]
        rooms_2d,
        #[cfg(feature = "dimension-3d")]
        soft_3d,
        #[cfg(feature = "dimension-3d")]
        rooms_3d,
    };
    PreparedAudioReverbZones::from_recorded(recorded)
}

pub(crate) fn assign_bus_slots(
    previous: &[Option<AudioBusId>; MAX_REVERB_BUSES],
    active: &[AudioBusId],
) -> Result<[Option<AudioBusId>; MAX_REVERB_BUSES], AudioError> {
    if active.len() > MAX_REVERB_BUSES {
        return Err(invalid_send("at most eight reverb buses can be active"));
    }
    let mut slots = [None; MAX_REVERB_BUSES];
    for (slot_idx, prev) in previous.iter().enumerate() {
        if let Some(bus) = prev
            && active.contains(bus)
        {
            slots[slot_idx] = Some(*bus);
        }
    }
    for &bus in active {
        if slots.contains(&Some(bus)) {
            continue;
        }
        let free = slots
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or_else(|| invalid_send("at most eight reverb buses can be active"))?;
        *free = Some(bus);
    }
    Ok(slots)
}

#[cfg(feature = "dimension-2d")]
struct RawRoomRow2D<'a> {
    priority: i32,
    name: &'a str,
    entity: Entity,
    geometry: PlacedZone2D,
    send: Option<RecordedAudioSendPayload>,
}

#[cfg(feature = "dimension-2d")]
fn collect_2d_rows(
    snap: &ZoneSnapshot2D,
    bindings: &AudioZoneBindings,
    room_entities: &HashMap<Entity, &AudioRoom>,
    resolve_bus: &mut impl FnMut(&AudioReverbSend) -> Result<AudioBusId, AudioError>,
) -> Result<(Vec<RecordedAudioSoftSend2D>, Vec<RecordedAudioRoomSend2D>), AudioError> {
    let mut soft_entries: Vec<(i32, Entity, RecordedAudioSoftSend2D)> = Vec::new();
    let mut room_entries: Vec<RawRoomRow2D<'_>> = Vec::new();

    for row in snap.raw_rows() {
        let send = snap
            .raw_override(&bindings.reverb_send, row.profile_slot)
            .map_err(|_| invalid_send("failed to decode AudioReverbSend override"))?;

        if let Some(room) = room_entities.get(&row.entity) {
            let Some(geometry) = row.geometry else {
                continue;
            };
            if geometry.is_global() {
                continue;
            }
            check_2d_depth(geometry)?;
            let payload = if let Some(send) = send {
                let bus = resolve_bus(&send)?;
                Some(RecordedAudioSendPayload {
                    bus,
                    layers: row.layers.value(),
                    listener_mask: send.listener_mask.value as u8,
                    weight: row.weight,
                    blend_distance: 0.0,
                    level: send.level.value,
                    fade_seconds: send.fade_seconds.value,
                })
            } else {
                None
            };
            room_entries.push(RawRoomRow2D {
                priority: row.priority,
                name: &room.name,
                entity: row.entity,
                geometry: geometry.to_placed(),
                send: payload,
            });
            continue;
        }

        let Some(send) = send else {
            continue;
        };
        if let Some(geom) = row.geometry {
            check_2d_depth(geom)?;
        }
        let bus = resolve_bus(&send)?;
        let placed = row.geometry.map_or(PlacedZone2D::Global, |geom| geom.to_placed());
        soft_entries.push((
            row.priority,
            row.entity,
            RecordedAudioSoftSend2D {
                priority: row.priority,
                geometry: placed,
                send: RecordedAudioSendPayload {
                    bus,
                    layers: row.layers.value(),
                    listener_mask: send.listener_mask.value as u8,
                    weight: row.weight,
                    blend_distance: row.blend_distance,
                    level: send.level.value,
                    fade_seconds: send.fade_seconds.value,
                },
            },
        ));
    }

    soft_entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    room_entries.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.name.cmp(b.name))
            .then_with(|| a.entity.cmp(&b.entity))
    });

    Ok((
        soft_entries.into_iter().map(|(_, _, r)| r).collect(),
        room_entries
            .into_iter()
            .map(|r| RecordedAudioRoomSend2D {
                priority: r.priority,
                geometry: r.geometry,
                send: r.send,
            })
            .collect(),
    ))
}

#[cfg(feature = "dimension-3d")]
struct RawRoomRow3D<'a> {
    priority: i32,
    name: &'a str,
    entity: Entity,
    geometry: PlacedZone3D,
    send: Option<RecordedAudioSendPayload>,
}

#[cfg(feature = "dimension-3d")]
fn collect_3d_rows(
    snap: &ZoneSnapshot3D,
    bindings: &AudioZoneBindings,
    room_entities: &HashMap<Entity, &AudioRoom>,
    resolve_bus: &mut impl FnMut(&AudioReverbSend) -> Result<AudioBusId, AudioError>,
) -> Result<(Vec<RecordedAudioSoftSend3D>, Vec<RecordedAudioRoomSend3D>), AudioError> {
    let mut soft_entries: Vec<(i32, Entity, RecordedAudioSoftSend3D)> = Vec::new();
    let mut room_entries: Vec<RawRoomRow3D<'_>> = Vec::new();

    for row in snap.raw_rows() {
        let send = snap
            .raw_override(&bindings.reverb_send, row.profile_slot)
            .map_err(|_| invalid_send("failed to decode AudioReverbSend override"))?;

        if let Some(room) = room_entities.get(&row.entity) {
            let Some(geometry) = row.geometry else {
                continue;
            };
            if geometry.is_global() {
                continue;
            }
            check_3d_depth(geometry)?;
            let payload = if let Some(send) = send {
                let bus = resolve_bus(&send)?;
                Some(RecordedAudioSendPayload {
                    bus,
                    layers: row.layers.value(),
                    listener_mask: send.listener_mask.value as u8,
                    weight: row.weight,
                    blend_distance: 0.0,
                    level: send.level.value,
                    fade_seconds: send.fade_seconds.value,
                })
            } else {
                None
            };
            room_entries.push(RawRoomRow3D {
                priority: row.priority,
                name: &room.name,
                entity: row.entity,
                geometry: geometry.to_placed(),
                send: payload,
            });
            continue;
        }

        let Some(send) = send else {
            continue;
        };
        if let Some(geom) = row.geometry {
            check_3d_depth(geom)?;
        }
        let bus = resolve_bus(&send)?;
        let placed = row.geometry.map_or(PlacedZone3D::Global, |geom| geom.to_placed());
        soft_entries.push((
            row.priority,
            row.entity,
            RecordedAudioSoftSend3D {
                priority: row.priority,
                geometry: placed,
                send: RecordedAudioSendPayload {
                    bus,
                    layers: row.layers.value(),
                    listener_mask: send.listener_mask.value as u8,
                    weight: row.weight,
                    blend_distance: row.blend_distance,
                    level: send.level.value,
                    fade_seconds: send.fade_seconds.value,
                },
            },
        ));
    }

    soft_entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    room_entries.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.name.cmp(b.name))
            .then_with(|| a.entity.cmp(&b.entity))
    });

    Ok((
        soft_entries.into_iter().map(|(_, _, r)| r).collect(),
        room_entries
            .into_iter()
            .map(|r| RecordedAudioRoomSend3D {
                priority: r.priority,
                geometry: r.geometry,
                send: r.send,
            })
            .collect(),
    ))
}

impl PreparedAudioReverbZones {
    /// Prepare a compiled immutable snapshot from its recorded form.
    pub fn from_recorded(recorded: RecordedAudioReverbZones) -> Result<Self, AudioError> {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let slots = &recorded.buses;
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let to_payload = |p: &RecordedAudioSendPayload| -> Result<PreparedPayload, AudioError> {
            let bus_slot = slots
                .iter()
                .position(|slot| *slot == Some(p.bus))
                .ok_or_else(|| invalid_send("reverb send references unmapped bus"))? as u8;
            Ok(PreparedPayload {
                bus_slot,
                layers: p.layers,
                listener_mask: p.listener_mask,
                weight: p.weight,
                blend_distance: p.blend_distance,
                level: p.level,
                fade_seconds: p.fade_seconds,
            })
        };

        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let mut max_entries = 0usize;

        #[cfg(feature = "dimension-2d")]
        let dim_2d = {
            let mut soft = Vec::with_capacity(recorded.soft_2d.len());
            for row in &recorded.soft_2d {
                let geom = row
                    .geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 2D zone geometry"))?;
                check_2d_depth(&geom)?;
                soft.push(PreparedSoftRow {
                    priority: row.priority,
                    geometry: (!geom.is_global()).then(|| Arc::new(geom)),
                    payload: to_payload(&row.send)?,
                });
            }
            let mut rooms = Vec::with_capacity(recorded.rooms_2d.len());
            for row in &recorded.rooms_2d {
                let geom = row
                    .geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 2D room geometry"))?;
                if geom.is_global() {
                    return Err(invalid_send("room geometry cannot be Global"));
                }
                check_2d_depth(&geom)?;
                rooms.push(PreparedRoomRow {
                    priority: row.priority,
                    geometry: Arc::new(geom),
                    payload: row.send.as_ref().map(to_payload).transpose()?,
                });
            }
            max_entries = max_entries.max(soft.len() + 1);
            PreparedDimension {
                soft: soft.into_boxed_slice(),
                rooms: rooms.into_boxed_slice(),
            }
        };

        #[cfg(feature = "dimension-3d")]
        let dim_3d = {
            let mut soft = Vec::with_capacity(recorded.soft_3d.len());
            for row in &recorded.soft_3d {
                let geom = row
                    .geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 3D zone geometry"))?;
                check_3d_depth(&geom)?;
                soft.push(PreparedSoftRow {
                    priority: row.priority,
                    geometry: (!geom.is_global()).then(|| Arc::new(geom)),
                    payload: to_payload(&row.send)?,
                });
            }
            let mut rooms = Vec::with_capacity(recorded.rooms_3d.len());
            for row in &recorded.rooms_3d {
                let geom = row
                    .geometry
                    .to_geometry()
                    .map_err(|_| invalid_send("invalid 3D room geometry"))?;
                if geom.is_global() {
                    return Err(invalid_send("room geometry cannot be Global"));
                }
                check_3d_depth(&geom)?;
                rooms.push(PreparedRoomRow {
                    priority: row.priority,
                    geometry: Arc::new(geom),
                    payload: row.send.as_ref().map(to_payload).transpose()?,
                });
            }
            max_entries = max_entries.max(soft.len() + 1);
            PreparedDimension {
                soft: soft.into_boxed_slice(),
                rooms: rooms.into_boxed_slice(),
            }
        };

        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let scratch = vec![NormalizedItem::default(); max_entries].into_boxed_slice();
        Ok(Self {
            buses: recorded.buses,
            #[cfg(feature = "dimension-2d")]
            dim_2d,
            #[cfg(feature = "dimension-3d")]
            dim_3d,
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            scratch,
            recorded,
        })
    }

    pub fn buses(&self) -> &[Option<AudioBusId>; MAX_REVERB_BUSES] {
        &self.buses
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Evaluate every enabled listener slot against its dimension's snapshot with zero allocations.
    pub fn mix(&mut self, listeners: &ListenerSet) -> ZoneMix {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            let mut out = ZoneMix {
                buses: self.buses,
                levels: [[0.0; MAX_REVERB_BUSES]; MAX_LISTENERS],
                fades: [None; MAX_REVERB_BUSES],
            };
            if self.buses.iter().all(Option::is_none) {
                return out;
            }
            for (slot, listener) in listeners.iter() {
                if !listener.enabled || !listener.state.position.is_finite() {
                    continue;
                }
                let filter = listeners.zone_filter(slot);
                let listener_bit = 1u8 << slot;
                match filter.dimension {
                    AudioGeometryDimension::TwoD => {
                        #[cfg(feature = "dimension-2d")]
                        evaluate_dimension_with(
                            &self.dim_2d,
                            &mut self.scratch,
                            listener.state.position.truncate(),
                            filter.layers,
                            listener_bit,
                            |geom, point| {
                                let proj = geom.project(point);
                                (proj.inside, proj.distance)
                            },
                            &mut out.levels[slot],
                            &mut out.fades,
                            None::<&mut fn(&NormalizedItem, f64)>,
                        );
                    }
                    AudioGeometryDimension::ThreeD => {
                        #[cfg(feature = "dimension-3d")]
                        evaluate_dimension_with(
                            &self.dim_3d,
                            &mut self.scratch,
                            listener.state.position,
                            filter.layers,
                            listener_bit,
                            |geom, point| {
                                let proj = geom.project(point);
                                (proj.inside, proj.distance)
                            },
                            &mut out.levels[slot],
                            &mut out.fades,
                            None::<&mut fn(&NormalizedItem, f64)>,
                        );
                    }
                }
            }
            out
        }
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            let _ = listeners;
            ZoneMix {
                buses: self.buses,
                levels: [[0.0; MAX_REVERB_BUSES]; MAX_LISTENERS],
                fades: [None; MAX_REVERB_BUSES],
            }
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_dimension_with<G, P: Copy, F: FnMut(&NormalizedItem, f64)>(
    dim: &PreparedDimension<G>,
    scratch: &mut [NormalizedItem],
    point: P,
    listener_layers: u32,
    listener_bit: u8,
    mut project: impl FnMut(&G, P) -> (bool, f32),
    out_levels: &mut [f64; MAX_REVERB_BUSES],
    out_fades: &mut [Option<f32>; MAX_REVERB_BUSES],
    mut on_contribution: Option<&mut F>,
) {
    let mut winning_room: Option<NormalizedItem> = None;
    for room in &dim.rooms {
        let (inside, _) = project(&room.geometry, point);
        if !inside {
            continue;
        }
        if let Some(payload) = &room.payload
            && (payload.layers & listener_layers) != 0
            && (payload.listener_mask & listener_bit) != 0
            && payload.weight > 0.0
        {
            winning_room = Some(NormalizedItem {
                priority: room.priority,
                factor: f64::from(payload.weight),
                bus_slot: payload.bus_slot,
                level: payload.level,
                fade_seconds: payload.fade_seconds,
                blend_distance: payload.blend_distance,
                layers: payload.layers,
                listener_mask: payload.listener_mask,
                from_room: true,
            });
        }
        break;
    }

    let mut len = 0usize;
    for soft in &dim.soft {
        let p = &soft.payload;
        if (p.layers & listener_layers) == 0 || (p.listener_mask & listener_bit) == 0 || p.weight <= 0.0 {
            continue;
        }
        let falloff = match &soft.geometry {
            None => 1.0,
            Some(geom) => {
                let (inside, distance) = project(geom, point);
                if inside {
                    1.0
                } else if p.blend_distance > 0.0 && distance < p.blend_distance {
                    (1.0 - distance / p.blend_distance).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
        };
        let factor = f64::from(falloff) * f64::from(p.weight);
        if factor <= 0.0 {
            continue;
        }
        if let Some(room) = winning_room
            && soft.priority < room.priority
        {
            scratch[len] = room;
            len += 1;
            winning_room = None;
        }
        scratch[len] = NormalizedItem {
            priority: soft.priority,
            factor,
            bus_slot: p.bus_slot,
            level: p.level,
            fade_seconds: p.fade_seconds,
            blend_distance: p.blend_distance,
            layers: p.layers,
            listener_mask: p.listener_mask,
            from_room: false,
        };
        len += 1;
    }
    if let Some(room) = winning_room {
        scratch[len] = room;
        len += 1;
    }

    let items = &scratch[..len];
    let mut remaining = 1.0_f64;
    let mut start = 0usize;
    while start < items.len() {
        let priority = items[start].priority;
        let mut end = start + 1;
        while end < items.len() && items[end].priority == priority {
            end += 1;
        }
        let group = &items[start..end];
        let coverage: f64 = group.iter().map(|item| item.factor).sum();
        let scale = remaining / coverage.max(1.0);
        for item in group {
            let weight = item.factor * scale;
            if weight > 0.0 {
                let slot = usize::from(item.bus_slot);
                out_levels[slot] += weight * f64::from(item.level);
                out_fades[slot] = Some(out_fades[slot].map_or(item.fade_seconds, |prev| prev.max(item.fade_seconds)));
                if let Some(ref mut cb) = on_contribution {
                    cb(item, weight);
                }
            }
        }
        remaining *= 1.0 - coverage.min(1.0);
        if remaining <= 0.0 {
            break;
        }
        start = end;
    }
}

#[doc(hidden)]
pub trait PreparedAudioReverbZonesInternal {
    fn recorded(&self) -> &RecordedAudioReverbZones;
}

impl PreparedAudioReverbZonesInternal for PreparedAudioReverbZones {
    fn recorded(&self) -> &RecordedAudioReverbZones {
        &self.recorded
    }
}

#[doc(hidden)]
pub trait RecordedAudioReverbZonesInternal {
    fn into_prepared_snapshot(self) -> Result<PreparedAudioReverbZones, AudioError>;
}

impl RecordedAudioReverbZonesInternal for RecordedAudioReverbZones {
    fn into_prepared_snapshot(self) -> Result<PreparedAudioReverbZones, AudioError> {
        self.into_prepared()
    }
}
