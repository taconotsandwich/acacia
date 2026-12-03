use glam::{Quat, Vec2, Vec3};

use crate::spatial::{
    diagnostics::{
        SpatialDiagnosticKind, SpatialDiagnosticSeverity, SpatialNodeRecord, SpatialRoomDimension, diagnose_nodes,
    },
    fields::Fields,
    geometry::{Pose, Pose2D, WorldPose},
    room::{PORTAL, ROOM, ZONE_2D, ZONE_3D},
    scene::Attached,
};
use acacia_editor_rs::PropertyValue;

fn attached(component: &str, enabled: bool, fields: Fields) -> Attached {
    Attached {
        component: component.to_owned(),
        enabled,
        fields,
    }
}

fn fields<const N: usize>(values: [(&str, PropertyValue); N]) -> Fields {
    Fields::new(values.map(|(k, v)| (k.to_owned(), v)))
}

fn text(value: &str) -> PropertyValue {
    PropertyValue::string(value)
}

fn shape(name: &str) -> PropertyValue {
    PropertyValue::enum_value(name, None)
}

fn num(value: f64) -> PropertyValue {
    PropertyValue::float(value)
}

fn node_3d(id: &str, attached: Vec<Attached>) -> SpatialNodeRecord {
    SpatialNodeRecord {
        node_id: id.to_owned(),
        node_name: id.to_owned(),
        pose: Some(WorldPose::ThreeD(Pose::from_tr(Vec3::ZERO, Quat::IDENTITY))),
        attached,
    }
}

fn node_2d(id: &str, attached: Vec<Attached>) -> SpatialNodeRecord {
    SpatialNodeRecord {
        node_id: id.to_owned(),
        node_name: id.to_owned(),
        pose: Some(WorldPose::TwoD(Pose2D::from_tr(Vec2::ZERO, 0.0))),
        attached,
    }
}

#[test]
fn diagnostics_flag_room_missing_disabled_conflicting_global_and_invalid_zones() {
    let missing = node_3d(
        "room_missing",
        vec![attached(ROOM, true, fields([("Name", text("Hall"))]))],
    );
    let disabled = node_3d(
        "room_disabled",
        vec![
            attached(ROOM, true, fields([("Name", text("Hall"))])),
            attached(ZONE_3D, false, fields([("Shape", shape("Box"))])),
        ],
    );
    let conflicting = node_3d(
        "room_conflict",
        vec![
            attached(ROOM, true, fields([("Name", text("Hall"))])),
            attached(ZONE_2D, true, fields([("Shape", shape("Rect"))])),
            attached(ZONE_3D, true, fields([("Shape", shape("Box"))])),
        ],
    );
    let global = node_3d(
        "room_global",
        vec![
            attached(ROOM, true, fields([("Name", text("GlobalRoom"))])),
            attached(ZONE_3D, true, fields([("Shape", shape("Global"))])),
        ],
    );
    let invalid_geom = node_3d(
        "room_invalid_hull",
        vec![
            attached(ROOM, true, fields([("Name", text("BadHull"))])),
            attached(ZONE_3D, true, fields([("Shape", shape("ConvexHull"))])),
        ],
    );

    let result = diagnose_nodes(&[missing, disabled, conflicting, global, invalid_geom]);
    let kinds: Vec<_> = result
        .iter()
        .map(|d| (d.node_id.as_str(), d.kind, d.severity))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (
                "room_missing",
                SpatialDiagnosticKind::MissingZone,
                SpatialDiagnosticSeverity::Error
            ),
            (
                "room_disabled",
                SpatialDiagnosticKind::DisabledZoneOnly,
                SpatialDiagnosticSeverity::Error
            ),
            (
                "room_conflict",
                SpatialDiagnosticKind::ConflictingZoneDimensions,
                SpatialDiagnosticSeverity::Error
            ),
            (
                "room_global",
                SpatialDiagnosticKind::GlobalZoneUnsupported,
                SpatialDiagnosticSeverity::Error
            ),
            (
                "room_invalid_hull",
                SpatialDiagnosticKind::InvalidZoneGeometry,
                SpatialDiagnosticSeverity::Error
            ),
        ]
    );
}

#[test]
fn diagnostics_flag_unsupported_portal_shapes_missing_rooms_and_mixed_dimensions() {
    let room_2d = node_2d(
        "room2d",
        vec![
            attached(ROOM, true, fields([("Name", text("Room2D"))])),
            attached(ZONE_2D, true, fields([("Shape", shape("Rect"))])),
        ],
    );
    let room_3d = node_3d(
        "room3d",
        vec![
            attached(ROOM, true, fields([("Name", text("Room3D"))])),
            attached(ZONE_3D, true, fields([("Shape", shape("Box"))])),
        ],
    );
    let unsupported_2d_portal = node_2d(
        "portal_capsule_2d",
        vec![
            attached(PORTAL, true, fields([("Name", text("Door2D"))])),
            attached(
                ZONE_2D,
                true,
                fields([
                    ("Shape", shape("Capsule")),
                    ("Radius", num(1.0)),
                    ("HalfHeight", num(1.0)),
                ]),
            ),
        ],
    );
    let unsupported_3d_portal = node_3d(
        "portal_cylinder_3d",
        vec![
            attached(PORTAL, true, fields([("Name", text("Door3D"))])),
            attached(
                ZONE_3D,
                true,
                fields([
                    ("Shape", shape("Cylinder")),
                    ("Radius", num(1.0)),
                    ("HalfHeight", num(1.0)),
                ]),
            ),
        ],
    );
    let missing_and_mismatched = node_3d(
        "portal_bad_refs",
        vec![
            attached(
                PORTAL,
                true,
                fields([
                    ("Name", text("MixedDoor")),
                    ("FrontRoom", text("Room2D")),
                    ("BackRoom", text("GhostRoom")),
                ]),
            ),
            attached(ZONE_3D, true, fields([("Shape", shape("Box"))])),
        ],
    );

    let diags = diagnose_nodes(&[
        room_2d,
        room_3d,
        unsupported_2d_portal,
        unsupported_3d_portal,
        missing_and_mismatched,
    ]);
    assert!(
        diags
            .iter()
            .any(|d| { d.node_id == "portal_capsule_2d" && d.kind == SpatialDiagnosticKind::UnsupportedPortalShape })
    );
    assert!(
        diags
            .iter()
            .any(|d| { d.node_id == "portal_cylinder_3d" && d.kind == SpatialDiagnosticKind::UnsupportedPortalShape })
    );
    assert!(
        diags
            .iter()
            .any(|d| { d.node_id == "portal_bad_refs" && d.kind == SpatialDiagnosticKind::MismatchedRoomDimension })
    );
    assert!(
        diags
            .iter()
            .any(|d| { d.node_id == "portal_bad_refs" && d.kind == SpatialDiagnosticKind::MissingRoomReference })
    );
}

#[test]
fn diagnostics_pass_clean_on_valid_2d_and_3d_rooms_and_portals() {
    let valid_2d_room = node_2d(
        "r2",
        vec![
            attached(ROOM, true, fields([("Name", text("Atrium2D"))])),
            attached(
                ZONE_2D,
                true,
                fields([("Shape", shape("Circle")), ("Radius", num(4.0))]),
            ),
        ],
    );
    let valid_2d_portal = node_2d(
        "p2",
        vec![
            attached(
                PORTAL,
                true,
                fields([("Name", text("Gate2D")), ("FrontRoom", text("Atrium2D"))]),
            ),
            attached(ZONE_2D, true, fields([("Shape", shape("Rect"))])),
        ],
    );
    let valid_3d_room = node_3d(
        "r3",
        vec![
            attached(ROOM, true, fields([("Name", text("Hall3D"))])),
            attached(ZONE_3D, true, fields([("Shape", shape("Box"))])),
        ],
    );
    let valid_3d_portal = node_3d(
        "p3",
        vec![
            attached(
                PORTAL,
                true,
                fields([("Name", text("Gate3D")), ("BackRoom", text("Hall3D"))]),
            ),
            attached(ZONE_3D, true, fields([("Shape", shape("Sphere"))])),
        ],
    );
    assert_eq!(SpatialRoomDimension::D2.label(), "2D");
    assert_eq!(SpatialRoomDimension::D3.label(), "3D");
    assert!(diagnose_nodes(&[valid_2d_room, valid_2d_portal, valid_3d_room, valid_3d_portal]).is_empty());
}
