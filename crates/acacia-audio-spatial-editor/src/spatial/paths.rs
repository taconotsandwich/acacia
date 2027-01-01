//! Acoustic paths from the selected source to each listener in either 2D or 3D,
//! resolved through `RoomGraph2D` / `RoomGraph3D` with co-located enabled
//! `Zone2D` / `Zone3D` geometries at real world position, rotation, and scale.

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio::engine::DiffractionInternal as _;
use acacia_audio::engine::Validate;
#[cfg(feature = "dimension-2d")]
use acacia_audio::spatial::rooms::RoomGraph2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio::spatial::rooms::RoomGraph3D;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio::{
    AudioDiffractionSettings, AudioError, AudioOcclusion, AudioPortal, AudioRoom, AudioSurfaceMaterialDefinition,
    spatial::{
        paths::VoicePath,
        rooms::{RoomGraph, RoomRoute, RoomSpace},
    },
};
#[cfg(feature = "dimension-2d")]
use acacia_zone::{ZoneGeometry2D, ZoneShape2D};
#[cfg(feature = "dimension-3d")]
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
use glam::{Vec2, Vec3};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_session_editor::document::{host, parse_valid};

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
use super::geometry::Pose;
use super::geometry::Segment;
#[cfg(feature = "dimension-3d")]
use super::room::{authored_shape, is_portal_shape_3d};
#[cfg(feature = "dimension-2d")]
use super::room::{authored_shape_2d, is_portal_shape_2d};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::{
    fields::Fields,
    geometry::{Color, WorldPose},
    room::{PORTAL, ROOM, ZONE_2D, ZONE_3D},
    scene::{self, Attached},
    source::{LISTENER, LISTENER_2D},
};

/// Sound paths in the theme's colors: direct in dim text, diffracted in
/// warn, transmitted in info, blocked in danger.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const DIRECT: Color = super::geometry::srgb(0xa8, 0xa5, 0xb2, 1.0);
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const DIFFRACTED: Color = super::geometry::srgb(0xff, 0x8f, 0x40, 1.0);
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const TRANSMITTED: Color = super::geometry::srgb(0x5e, 0xb1, 0xff, 1.0);
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const BLOCKED: Color = super::geometry::srgb(0xff, 0x63, 0x69, 1.0);

/// Placed 2D and 3D rooms, portals, and listeners in the open world.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Default)]
pub(super) struct Placed {
    #[cfg(feature = "dimension-2d")]
    rooms_2d: Vec<(AudioRoom, i32, ZoneGeometry2D)>,
    #[cfg(feature = "dimension-2d")]
    portals_2d: Vec<(AudioPortal, ZoneGeometry2D)>,
    #[cfg(feature = "dimension-2d")]
    listeners_2d: Vec<Vec2>,
    #[cfg(feature = "dimension-3d")]
    rooms_3d: Vec<(AudioRoom, i32, ZoneGeometry3D)>,
    #[cfg(feature = "dimension-3d")]
    portals_3d: Vec<(AudioPortal, ZoneGeometry3D)>,
    #[cfg(feature = "dimension-3d")]
    listeners_3d: Vec<Vec3>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn optional(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn authored_room(fields: &Fields) -> Result<AudioRoom, AudioError> {
    Ok(AudioRoom::default()
        .with_name(fields.text("Name").to_owned())?
        .with_wall_material(optional(fields.text("WallMaterial")))?)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn authored_portal(fields: &Fields) -> Result<AudioPortal, AudioError> {
    Ok(AudioPortal::default()
        .with_name(fields.text("Name").to_owned())?
        .with_front_room(optional(fields.text("FrontRoom")))?
        .with_back_room(optional(fields.text("BackRoom")))?
        .with_openness(fields.scalar("Openness"))?)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Placed {
    /// Add one 3D node's spatial components using full world pose and scale.
    #[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
    pub(super) fn add_node(&mut self, attached: &[Attached], pose: Pose) {
        self.add_node_world(attached, WorldPose::ThreeD(pose));
    }

    /// Add one 2D or 3D node's spatial components using full world pose and scale.
    pub(super) fn add_node_world(&mut self, attached: &[Attached], pose: WorldPose) {
        let find_enabled = |id: &str| {
            attached
                .iter()
                .find(|entry| entry.component == id && entry.enabled)
                .map(|entry| &entry.fields)
        };
        let zone_2d = find_enabled(ZONE_2D);
        let zone_3d = find_enabled(ZONE_3D);
        let conflicted = zone_2d.is_some() && zone_3d.is_some();

        for component in attached.iter().filter(|entry| entry.enabled) {
            match component.component.as_str() {
                ROOM if !conflicted => match pose {
                    WorldPose::TwoD(pose2d) => {
                        #[cfg(feature = "dimension-2d")]
                        {
                            let Some(zone_fields) = zone_2d else { continue };
                            let shape = authored_shape_2d(zone_fields);
                            if matches!(shape, ZoneShape2D::Global) {
                                continue;
                            }
                            if let (Ok(room), Ok(geom)) = (
                                authored_room(&component.fields),
                                ZoneGeometry2D::prepare(&shape, pose2d.position, pose2d.rotation, pose2d.scale),
                            ) {
                                let priority = zone_fields.scalar("Priority") as i32;
                                self.rooms_2d.push((room, priority, geom));
                            }
                        }
                        #[cfg(not(feature = "dimension-2d"))]
                        let _ = pose2d;
                    }
                    WorldPose::ThreeD(pose3d) => {
                        #[cfg(feature = "dimension-3d")]
                        {
                            let Some(zone_fields) = zone_3d else { continue };
                            let shape = authored_shape(zone_fields);
                            if matches!(shape, ZoneShape3D::Global) {
                                continue;
                            }
                            if let (Ok(room), Ok(geom)) = (
                                authored_room(&component.fields),
                                ZoneGeometry3D::prepare(&shape, pose3d.position, pose3d.rotation, pose3d.scale),
                            ) {
                                let priority = zone_fields.scalar("Priority") as i32;
                                self.rooms_3d.push((room, priority, geom));
                            }
                        }
                        #[cfg(not(feature = "dimension-3d"))]
                        let _ = pose3d;
                    }
                },
                PORTAL if !conflicted => match pose {
                    WorldPose::TwoD(pose2d) => {
                        #[cfg(feature = "dimension-2d")]
                        {
                            let Some(zone_fields) = zone_2d else { continue };
                            let shape = authored_shape_2d(zone_fields);
                            if !is_portal_shape_2d(&shape) {
                                continue;
                            }
                            if let (Ok(portal), Ok(geom)) = (
                                authored_portal(&component.fields),
                                ZoneGeometry2D::prepare(&shape, pose2d.position, pose2d.rotation, pose2d.scale),
                            ) {
                                self.portals_2d.push((portal, geom));
                            }
                        }
                        #[cfg(not(feature = "dimension-2d"))]
                        let _ = pose2d;
                    }
                    WorldPose::ThreeD(pose3d) => {
                        #[cfg(feature = "dimension-3d")]
                        {
                            let Some(zone_fields) = zone_3d else { continue };
                            let shape = authored_shape(zone_fields);
                            if !is_portal_shape_3d(&shape) {
                                continue;
                            }
                            if let (Ok(portal), Ok(geom)) = (
                                authored_portal(&component.fields),
                                ZoneGeometry3D::prepare(&shape, pose3d.position, pose3d.rotation, pose3d.scale),
                            ) {
                                self.portals_3d.push((portal, geom));
                            }
                        }
                        #[cfg(not(feature = "dimension-3d"))]
                        let _ = pose3d;
                    }
                },
                #[cfg(feature = "dimension-3d")]
                LISTENER => {
                    if let WorldPose::ThreeD(pose3d) = pose {
                        self.listeners_3d.push(pose3d.position);
                    }
                }
                #[cfg(feature = "dimension-2d")]
                LISTENER_2D => {
                    if let WorldPose::TwoD(pose2d) = pose {
                        self.listeners_2d.push(pose2d.position);
                    }
                }
                _ => {}
            }
        }
    }

    #[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
    pub(super) fn add_node_2d(&mut self, attached: &[Attached], pose: crate::spatial::geometry::Pose2D) {
        self.add_node_world(attached, WorldPose::TwoD(pose));
    }

    #[cfg(feature = "dimension-3d")]
    pub(super) fn ways(&self, source: Vec3, transmission: impl FnMut(&str) -> Option<AudioOcclusion>) -> Vec<Segment> {
        let rooms: Vec<_> = self
            .rooms_3d
            .iter()
            .map(|(room, priority, at)| (room, *priority, at))
            .collect();
        let portals: Vec<_> = self.portals_3d.iter().map(|(door, at)| (door, at)).collect();
        let mut graph = RoomGraph3D::new(&rooms, &portals);
        graph.resolve_walls(&rooms, transmission);
        let settings = AudioDiffractionSettings::default();
        self.listeners_3d
            .iter()
            .flat_map(|listener| way_segments(&graph, source, *listener, &settings, |p| p))
            .collect()
    }

    #[cfg(feature = "dimension-2d")]
    pub(super) fn ways_2d(
        &self,
        source: Vec2,
        transmission: impl FnMut(&str) -> Option<AudioOcclusion>,
    ) -> Vec<Segment> {
        let rooms: Vec<_> = self
            .rooms_2d
            .iter()
            .map(|(room, priority, at)| (room, *priority, at))
            .collect();
        let portals: Vec<_> = self.portals_2d.iter().map(|(door, at)| (door, at)).collect();
        let mut graph = RoomGraph2D::new(&rooms, &portals);
        graph.resolve_walls(&rooms, transmission);
        let settings = AudioDiffractionSettings::default();
        self.listeners_2d
            .iter()
            .flat_map(|listener| way_segments(&graph, source, *listener, &settings, |p| p.extend(0.0)))
            .collect()
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn way_segments<S: RoomSpace>(
    graph: &RoomGraph<S>,
    source: S::Point,
    listener: S::Point,
    settings: &AudioDiffractionSettings,
    lift: impl Fn(S::Point) -> Vec3,
) -> Vec<Segment> {
    let straight = |color| {
        vec![Segment {
            from: lift(source),
            to: lift(listener),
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
        .filter(|route| path == through_portals::<S>(route, source, settings));
    let Some(route) = around else {
        return straight(TRANSMITTED);
    };
    let mut from = lift(source);
    let stops = route.crossings.into_iter().map(&lift).chain([lift(listener)]);
    stops
        .map(|to| Segment {
            from: std::mem::replace(&mut from, to),
            to,
            color: DIFFRACTED,
        })
        .collect()
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn through_portals<S: RoomSpace>(
    route: &RoomRoute<S::Point>,
    source: S::Point,
    settings: &AudioDiffractionSettings,
) -> VoicePath {
    VoicePath {
        gain: route.openness,
        offset: S::lift_offset(S::sub(route.virtual_position, source)),
        occlusion: AudioOcclusion {
            occlusion: 0.0,
            obstruction: settings.obstruction(route.angle),
        },
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn transmission(reference: &str) -> Option<AudioOcclusion> {
    let asset = match reference.strip_prefix("project://") {
        Some(key) => host::asset_at_path(key.split('#').next().unwrap_or(key)),
        None => host::asset(reference),
    };
    let source = host::read_bytes(&asset.ok()??.id).ok()?;
    let text = String::from_utf8(source).ok()?;
    let material = parse_valid(&text, AudioSurfaceMaterialDefinition::validate).ok()?;
    Some(material.transmission)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn collect_world_placed() -> Result<Placed, acacia_editor_rs::EditorContextError> {
    let mut placed = Placed::default();
    for node in scene::world()? {
        let interesting = node
            .attached
            .iter()
            .any(|attached| [ROOM, PORTAL, LISTENER, LISTENER_2D].contains(&attached.component.as_str()));
        if interesting && let Some(pose) = scene::world_pose_of(&node.node)? {
            placed.add_node_world(&node.attached, pose);
        }
    }
    Ok(placed)
}

#[cfg(feature = "dimension-3d")]
pub(crate) fn from_source_3d(source: Vec3) -> Result<Vec<Segment>, acacia_editor_rs::EditorContextError> {
    Ok(collect_world_placed()?.ways(source, transmission))
}

#[cfg(not(feature = "dimension-3d"))]
pub(crate) fn from_source_3d(_source: Vec3) -> Result<Vec<Segment>, acacia_editor_rs::EditorContextError> {
    Ok(Vec::new())
}

#[cfg(feature = "dimension-2d")]
pub(crate) fn from_source_2d(source: Vec2) -> Result<Vec<Segment>, acacia_editor_rs::EditorContextError> {
    Ok(collect_world_placed()?.ways_2d(source, transmission))
}

#[cfg(not(feature = "dimension-2d"))]
pub(crate) fn from_source_2d(_source: Vec2) -> Result<Vec<Segment>, acacia_editor_rs::EditorContextError> {
    Ok(Vec::new())
}
