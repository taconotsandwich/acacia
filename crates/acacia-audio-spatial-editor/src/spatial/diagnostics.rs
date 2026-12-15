//! Authoring diagnostics for `AudioRoom` and `AudioPortal` nodes paired with
//! co-located `Zone2D` / `Zone3D` bounds.

use std::collections::HashMap;
use std::fmt;

use acacia_zone::{ZoneGeometry2D, ZoneGeometry3D, ZoneShape2D, ZoneShape3D};

use super::{
    geometry::WorldPose,
    room::{PORTAL, ROOM, ZoneAttachment, authored_shape, authored_shape_2d, is_portal_shape_2d, is_portal_shape_3d},
    scene::{self, Attached},
};

/// Spatial dimension of a resolved `AudioRoom` or `AudioPortal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialRoomDimension {
    D2,
    D3,
}

impl SpatialRoomDimension {
    pub fn label(self) -> &'static str {
        match self {
            Self::D2 => "2D",
            Self::D3 => "3D",
        }
    }
}

/// Severity of an authored spatial room/portal diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialDiagnosticSeverity {
    Error,
    Warning,
}

/// Specific validation category for `AudioRoom` / `AudioPortal` authoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialDiagnosticKind {
    MissingZone,
    DisabledZoneOnly,
    ConflictingZoneDimensions,
    GlobalZoneUnsupported,
    InvalidZoneGeometry,
    UnsupportedPortalShape,
    MissingRoomReference,
    MismatchedRoomDimension,
}

/// One actionable authoring diagnostic emitted for an `AudioRoom` or `AudioPortal` node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialDiagnostic {
    pub node_id: String,
    pub node_name: String,
    pub component: String,
    pub kind: SpatialDiagnosticKind,
    pub severity: SpatialDiagnosticSeverity,
    pub message: String,
}

/// Input describing one world node for pure diagnostic validation.
#[derive(Clone, Debug)]
pub(crate) struct SpatialNodeRecord {
    pub(crate) node_id: String,
    pub(crate) node_name: String,
    pub(crate) pose: Option<WorldPose>,
    pub(crate) attached: Vec<Attached>,
}

/// Failure while reading the active open editor world to diagnose spatial audio nodes.
#[derive(Debug)]
pub enum SpatialDiagnosticsError {
    ReadWorld(acacia_editor_rs::EditorContextError),
    ReadWorldPose {
        node_id: String,
        source: acacia_editor_rs::EditorContextError,
    },
}

impl fmt::Display for SpatialDiagnosticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadWorld(source) => write!(f, "{source}"),
            Self::ReadWorldPose { source, .. } => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for SpatialDiagnosticsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadWorld(source) => Some(source),
            Self::ReadWorldPose { source, .. } => Some(source),
        }
    }
}

/// Validates all `AudioRoom` and `AudioPortal` nodes in the active open editor world.
pub fn diagnose_open_world() -> Result<Vec<SpatialDiagnostic>, SpatialDiagnosticsError> {
    let world_nodes = scene::world().map_err(SpatialDiagnosticsError::ReadWorld)?;
    let mut records = Vec::with_capacity(world_nodes.len());
    for node in world_nodes {
        let relevant = node
            .attached
            .iter()
            .any(|attached| attached.component == ROOM || attached.component == PORTAL);
        let pose = if relevant {
            scene::world_pose_of(&node.node).map_err(|source| SpatialDiagnosticsError::ReadWorldPose {
                node_id: node.node.clone(),
                source,
            })?
        } else {
            None
        };
        records.push(SpatialNodeRecord {
            node_id: node.node,
            node_name: node.name,
            pose,
            attached: node.attached,
        });
    }
    Ok(diagnose_nodes(&records))
}

pub(crate) fn diagnose_nodes(nodes: &[SpatialNodeRecord]) -> Vec<SpatialDiagnostic> {
    let mut diagnostics = Vec::new();
    let mut room_dimensions: HashMap<String, SpatialRoomDimension> = HashMap::new();

    for node in nodes {
        let Some(room) = node
            .attached
            .iter()
            .find(|entry| entry.component == ROOM && entry.enabled)
        else {
            continue;
        };
        let dim = validate_zone_for_node(node, ROOM, false, &mut diagnostics);
        let room_name = room.fields.text("Name").trim();
        if !room_name.is_empty()
            && let Some(dim) = dim
        {
            room_dimensions.entry(room_name.to_owned()).or_insert(dim);
        }
    }

    for node in nodes {
        let Some(portal) = node
            .attached
            .iter()
            .find(|entry| entry.component == PORTAL && entry.enabled)
        else {
            continue;
        };
        let portal_dim = validate_zone_for_node(node, PORTAL, true, &mut diagnostics);
        for side in ["FrontRoom", "BackRoom"] {
            let room_name = portal.fields.text(side).trim();
            if room_name.is_empty() {
                continue;
            }
            match room_dimensions.get(room_name) {
                None => diagnostics.push(SpatialDiagnostic {
                    node_id: node.node_id.clone(),
                    node_name: node.node_name.clone(),
                    component: PORTAL.to_string(),
                    kind: SpatialDiagnosticKind::MissingRoomReference,
                    severity: SpatialDiagnosticSeverity::Error,
                    message: format!(
                        "Node '{}' AudioPortal {side} references missing or invalid room '{room_name}'.",
                        node.node_name
                    ),
                }),
                Some(&room_dim) => {
                    if let Some(dim) = portal_dim
                        && room_dim != dim
                    {
                        diagnostics.push(SpatialDiagnostic {
                            node_id: node.node_id.clone(),
                            node_name: node.node_name.clone(),
                            component: PORTAL.to_string(),
                            kind: SpatialDiagnosticKind::MismatchedRoomDimension,
                            severity: SpatialDiagnosticSeverity::Error,
                            message: format!(
                                "Node '{}' {} AudioPortal {side} references {} room '{room_name}' \
                                 (dimensions must match).",
                                node.node_name,
                                dim.label(),
                                room_dim.label(),
                            ),
                        });
                    }
                }
            }
        }
    }

    diagnostics
}

fn validate_zone_for_node(
    node: &SpatialNodeRecord,
    component: &str,
    portal_only: bool,
    diagnostics: &mut Vec<SpatialDiagnostic>,
) -> Option<SpatialRoomDimension> {
    let zones = ZoneAttachment::from_attached(&node.attached);
    let label = if component == ROOM { "AudioRoom" } else { "AudioPortal" };
    if zones.has_conflict() {
        diagnostics.push(SpatialDiagnostic {
            node_id: node.node_id.clone(),
            node_name: node.node_name.clone(),
            component: component.to_string(),
            kind: SpatialDiagnosticKind::ConflictingZoneDimensions,
            severity: SpatialDiagnosticSeverity::Error,
            message: format!(
                "Node '{}' {label} has both Zone2D and Zone3D enabled; remove or disable one.",
                node.node_name
            ),
        });
        return None;
    }

    match (zones.zone_2d, zones.zone_3d) {
        (Some((fields, true)), _) => {
            let shape = authored_shape_2d(fields);
            if matches!(shape, ZoneShape2D::Global) {
                diagnostics.push(SpatialDiagnostic {
                    node_id: node.node_id.clone(),
                    node_name: node.node_name.clone(),
                    component: component.to_string(),
                    kind: SpatialDiagnosticKind::GlobalZoneUnsupported,
                    severity: SpatialDiagnosticSeverity::Error,
                    message: format!(
                        "Node '{}' {label} uses Global Zone2D shape; choose a finite 2D shape.",
                        node.node_name
                    ),
                });
                return None;
            }
            if portal_only && !is_portal_shape_2d(&shape) {
                diagnostics.push(SpatialDiagnostic {
                    node_id: node.node_id.clone(),
                    node_name: node.node_name.clone(),
                    component: component.to_string(),
                    kind: SpatialDiagnosticKind::UnsupportedPortalShape,
                    severity: SpatialDiagnosticSeverity::Error,
                    message: format!(
                        "Node '{}' AudioPortal 2D only supports Rect or Circle Zone2D shapes (found {}).",
                        node.node_name,
                        fields.text("Shape"),
                    ),
                });
                return None;
            }
            let geom_ok = match node.pose {
                Some(WorldPose::TwoD(pose)) => {
                    ZoneGeometry2D::prepare(&shape, pose.position, pose.rotation, pose.scale).map(|_| ())
                }
                Some(WorldPose::ThreeD(_)) => {
                    diagnostics.push(SpatialDiagnostic {
                        node_id: node.node_id.clone(),
                        node_name: node.node_name.clone(),
                        component: component.to_string(),
                        kind: SpatialDiagnosticKind::InvalidZoneGeometry,
                        severity: SpatialDiagnosticSeverity::Error,
                        message: format!(
                            "Node '{}' {label} has Zone2D on a 3D node; match the node dimension.",
                            node.node_name
                        ),
                    });
                    return None;
                }
                None => shape.validate(),
            };
            if let Err(err) = geom_ok {
                diagnostics.push(SpatialDiagnostic {
                    node_id: node.node_id.clone(),
                    node_name: node.node_name.clone(),
                    component: component.to_string(),
                    kind: SpatialDiagnosticKind::InvalidZoneGeometry,
                    severity: SpatialDiagnosticSeverity::Error,
                    message: format!("Node '{}' {label} has invalid Zone2D geometry: {err}.", node.node_name),
                });
                return None;
            }
            Some(SpatialRoomDimension::D2)
        }
        (_, Some((fields, true))) => {
            let shape = authored_shape(fields);
            if matches!(shape, ZoneShape3D::Global) {
                diagnostics.push(SpatialDiagnostic {
                    node_id: node.node_id.clone(),
                    node_name: node.node_name.clone(),
                    component: component.to_string(),
                    kind: SpatialDiagnosticKind::GlobalZoneUnsupported,
                    severity: SpatialDiagnosticSeverity::Error,
                    message: format!(
                        "Node '{}' {label} uses Global Zone3D shape; choose a finite 3D shape.",
                        node.node_name
                    ),
                });
                return None;
            }
            if portal_only && !is_portal_shape_3d(&shape) {
                diagnostics.push(SpatialDiagnostic {
                    node_id: node.node_id.clone(),
                    node_name: node.node_name.clone(),
                    component: component.to_string(),
                    kind: SpatialDiagnosticKind::UnsupportedPortalShape,
                    severity: SpatialDiagnosticSeverity::Error,
                    message: format!(
                        "Node '{}' AudioPortal 3D only supports Box or Sphere Zone3D shapes (found {}).",
                        node.node_name,
                        fields.text("Shape"),
                    ),
                });
                return None;
            }
            let geom_ok = match node.pose {
                Some(WorldPose::ThreeD(pose)) => {
                    ZoneGeometry3D::prepare(&shape, pose.position, pose.rotation, pose.scale).map(|_| ())
                }
                Some(WorldPose::TwoD(_)) => {
                    diagnostics.push(SpatialDiagnostic {
                        node_id: node.node_id.clone(),
                        node_name: node.node_name.clone(),
                        component: component.to_string(),
                        kind: SpatialDiagnosticKind::InvalidZoneGeometry,
                        severity: SpatialDiagnosticSeverity::Error,
                        message: format!(
                            "Node '{}' {label} has Zone3D on a 2D node; match the node dimension.",
                            node.node_name
                        ),
                    });
                    return None;
                }
                None => shape.validate(),
            };
            if let Err(err) = geom_ok {
                diagnostics.push(SpatialDiagnostic {
                    node_id: node.node_id.clone(),
                    node_name: node.node_name.clone(),
                    component: component.to_string(),
                    kind: SpatialDiagnosticKind::InvalidZoneGeometry,
                    severity: SpatialDiagnosticSeverity::Error,
                    message: format!("Node '{}' {label} has invalid Zone3D geometry: {err}.", node.node_name),
                });
                return None;
            }
            Some(SpatialRoomDimension::D3)
        }
        (Some((_, false)), _) | (_, Some((_, false))) => {
            diagnostics.push(SpatialDiagnostic {
                node_id: node.node_id.clone(),
                node_name: node.node_name.clone(),
                component: component.to_string(),
                kind: SpatialDiagnosticKind::DisabledZoneOnly,
                severity: SpatialDiagnosticSeverity::Error,
                message: format!(
                    "Node '{}' {label} has a disabled Zone2D/Zone3D; enable it to supply room bounds.",
                    node.node_name
                ),
            });
            None
        }
        (None, None) => {
            diagnostics.push(SpatialDiagnostic {
                node_id: node.node_id.clone(),
                node_name: node.node_name.clone(),
                component: component.to_string(),
                kind: SpatialDiagnosticKind::MissingZone,
                severity: SpatialDiagnosticSeverity::Error,
                message: format!(
                    "Node '{}' {label} requires a co-located enabled Zone2D or Zone3D component.",
                    node.node_name
                ),
            });
            None
        }
    }
}

/// Formats spatial authoring diagnostics for the Spatial Audio hub window.
pub(crate) fn format_diagnostics(diagnostics: &[SpatialDiagnostic]) -> String {
    if diagnostics.is_empty() {
        return "No spatial room/portal issues found.".to_string();
    }
    diagnostics
        .iter()
        .map(|entry| entry.message.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
