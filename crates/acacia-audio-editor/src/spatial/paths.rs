//! The way sound takes from the selected source to each listener, worked out
//! by the room graph the runtime routes voices with, from the same components.
//! The graph takes the default diffraction settings: the runtime's are live
//! values with no authored home.

use acacia_audio::{
    AudioDiffractionSettings, AudioPortal, AudioRoom, AudioSurfaceMaterial, OcclusionParams,
    ReverbZoneBounds,
    spatial::{
        paths::VoicePath,
        rooms::{RoomGraph, RoomRoute, world_bounds},
    },
};
use glam::Vec3;

use acacia_audio_session_editor::document::{host, parse_valid};

use super::{
    fields::Fields,
    geometry::{Color, Pose, Segment},
    room::{PORTAL, ROOM, authored_bounds},
    scene::{self, Attached},
    source::LISTENER,
};

/// Source and listener share a space.
const DIRECT: Color = [0.9, 0.9, 0.9, 1.0];
/// Around the corners of the portals.
const DIFFRACTED: Color = [1.0, 0.8, 0.2, 1.0];
/// Straight through the walls.
const TRANSMITTED: Color = [0.3, 0.7, 1.0, 1.0];
/// No way at all: this listener hears nothing.
const BLOCKED: Color = [0.7, 0.15, 0.15, 1.0];

/// The world's rooms and portals where the runtime would place them, and its
/// listeners.
#[derive(Default)]
pub(super) struct Placed {
    rooms: Vec<(AudioRoom, ReverbZoneBounds)>,
    portals: Vec<(AudioPortal, ReverbZoneBounds)>,
    listeners: Vec<Vec3>,
}

fn optional(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

/// The fields of a room the graph reads. The mix fields stay empty.
fn authored_room(fields: &Fields, bounds: ReverbZoneBounds) -> AudioRoom {
    AudioRoom {
        name: fields.text("Name").to_owned(),
        bounds,
        priority: fields.scalar("Priority") as i32,
        reverb_bus: None,
        reverb_level: 0.0,
        room_tone: None,
        room_tone_volume: 0.0,
        wall_material: optional(fields.text("WallMaterial")),
    }
}

fn authored_portal(fields: &Fields, bounds: ReverbZoneBounds) -> AudioPortal {
    AudioPortal {
        name: fields.text("Name").to_owned(),
        bounds,
        front_room: optional(fields.text("FrontRoom")),
        back_room: optional(fields.text("BackRoom")),
        openness: fields.scalar("Openness"),
    }
}

impl Placed {
    /// Take in `attached`, on a node at `pose`. A component the graph does not
    /// read adds nothing.
    pub(super) fn add(&mut self, attached: &Attached, pose: Pose) {
        let fields = &attached.fields;
        let authored = authored_bounds(fields);
        let placed = world_bounds(authored, pose.position, pose.rotation);
        match attached.component.as_str() {
            ROOM => self.rooms.push((authored_room(fields, authored), placed)),
            PORTAL => self
                .portals
                .push((authored_portal(fields, authored), placed)),
            LISTENER => self.listeners.push(pose.position),
            _ => {}
        }
    }

    /// The way from `source` to each listener. `transmission` says what the
    /// material a room's walls name lets through.
    pub(super) fn ways(
        &self,
        source: Vec3,
        transmission: impl FnMut(&str) -> Option<OcclusionParams>,
    ) -> Vec<Segment> {
        let rooms: Vec<_> = self.rooms.iter().map(|(room, at)| (room, *at)).collect();
        let portals: Vec<_> = self.portals.iter().map(|(door, at)| (door, *at)).collect();
        let mut graph = RoomGraph::new(&rooms, &portals);
        graph.resolve_walls(&rooms, transmission);
        let settings = AudioDiffractionSettings::default();
        self.listeners
            .iter()
            .flat_map(|listener| way(&graph, source, *listener, &settings))
            .collect()
    }
}

/// The lines of the one way the graph takes. Straight unless it goes around.
fn way(
    graph: &RoomGraph,
    source: Vec3,
    listener: Vec3,
    settings: &AudioDiffractionSettings,
) -> Vec<Segment> {
    let straight = |color| {
        vec![Segment {
            from: source,
            to: listener,
            color,
        }]
    };
    let Some(path) = graph.path(source, listener, settings) else {
        return straight(DIRECT);
    };
    if path.gain == 0.0 {
        return straight(BLOCKED);
    }
    let around = graph
        .route(source, listener, settings)
        .filter(|route| path == through_portals(route, source, settings));
    let Some(route) = around else {
        return straight(TRANSMITTED);
    };
    let mut from = source;
    let stops = route.crossings.into_iter().chain([listener]);
    stops
        .map(|to| Segment {
            from: std::mem::replace(&mut from, to),
            to,
            color: DIFFRACTED,
        })
        .collect()
}

/// What the graph publishes when it takes `route`. Telling this from the way
/// through the walls by a single field would fail on a straight route, which
/// has no offset either.
fn through_portals(
    route: &RoomRoute,
    source: Vec3,
    settings: &AudioDiffractionSettings,
) -> VoicePath {
    VoicePath {
        gain: route.openness,
        offset: route.virtual_position - source,
        occlusion: OcclusionParams {
            occlusion: 0.0,
            obstruction: settings.obstruction(route.angle_degrees),
        },
    }
}

/// What the material document `reference` names lets through. One no asset
/// answers is no wall, as it is to the runtime.
fn transmission(reference: &str) -> Option<OcclusionParams> {
    let asset = match reference.strip_prefix("project://") {
        Some(key) => host::asset_at_path(key.split('#').next().unwrap_or(key)),
        None => host::asset(reference),
    };
    let source = host::read_bytes(&asset.ok()??.id).ok()?;
    let text = String::from_utf8(source).ok()?;
    let material = parse_valid(&text, AudioSurfaceMaterial::validate).ok()?;
    Some(material.transmission)
}

/// The way from `source` to each listener of the open world.
pub(crate) fn from_source(source: Vec3) -> Result<Vec<Segment>, String> {
    let mut placed = Placed::default();
    for node in scene::world()? {
        let read =
            |attached: &&Attached| [ROOM, PORTAL, LISTENER].contains(&attached.component.as_str());
        for attached in node.attached.iter().filter(read) {
            if let Some(pose) = scene::pose_of(&node.node)? {
                placed.add(attached, pose);
            }
        }
    }
    Ok(placed.ways(source, transmission))
}
