//! Package route specifications for 3D terrain authoring.

#[cfg(feature = "routes")]
use acacia_editor_protocol::routes::{PackageRouteGroup, undoable::UndoableRoutes};
use acacia_editor_protocol::routes::{RefreshTarget, RouteRequirement};

acacia_editor_protocol::route_group! {
    pub enum Terrain3DRoute in "acacia-terrain3d";
    pub static ROUTES;
    EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH => ApplyBrush {
        api: "Acacia.Editor.Session.Terrain3D.ApplyBrush",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Apply a sculpt, paint or hole brush edit to a 3D terrain node's authored tile assets.",
        arguments: [
            ("node", "string", true, "Node id of the 3D node carrying Terrain3D."),
            (
                "operation",
                "string: setHeight | addHeight | smooth | flatten | paint | setHole",
                true,
                "Brush operation to apply."
            ),
            ("position", "vec3", true, "World-space brush centre [x, y, z]."),
            ("radius", "f32", true, "Positive finite brush radius in world metres."),
            ("height", "f32", false, "Target height in world metres for setHeight."),
            (
                "delta",
                "f32",
                false,
                "Height delta in world metres for addHeight (positive raises, negative lowers)."
            ),
            ("targetHeight", "f32", false, "Target height in world metres for flatten."),
            ("strength", "f32", false, "Blend strength in [0, 1] for smooth, flatten and paint."),
            (
                "falloff",
                "f32",
                false,
                "Falloff selector for addHeight, smooth, flatten and paint \
                 (0 = constant, 1 = linear, other non-negative = smoothstep)."
            ),
            ("layerIndex", "i32", false, "Zero-based material layer index for paint."),
            ("isHole", "bool", false, "Whether to set (true) or clear (false) holes for setHole."),
            ("label", "string", false, "Optional undo step label."),
        ],
        result: "command result",
        requirements: [
            RouteRequirement::OpenProject,
            RouteRequirement::ActiveWorld,
            RouteRequirement::EnginePackage("acacia-terrain3d"),
        ],
        refresh: [
            RefreshTarget::World,
            RefreshTarget::Assets,
            RefreshTarget::Inspector,
            RefreshTarget::Console,
            RefreshTarget::Viewport,
            RefreshTarget::History,
        ],
        notes: [
            "Refused while Play is active; succeeds again once Play ends.",
            "Rewrites and reimports every affected .terrain-tile atomically as one undo step.",
        ],
    }
    EDITOR_SESSION_TERRAIN3D_QUERY => Query {
        api: "Acacia.Editor.Session.Terrain3D.Query",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Raycast a world-space ray against a 3D terrain node's authored tile assets.",
        arguments: [
            ("node", "string", true, "Node id of the 3D node carrying Terrain3D."),
            ("origin", "vec3", true, "World-space ray origin [x, y, z]."),
            ("direction", "vec3", true, "Non-zero finite world-space ray direction [x, y, z]."),
            (
                "maxDistance",
                "f32",
                false,
                "Optional positive finite maximum ray distance in world metres."
            ),
        ],
        result: "query result object { hit, position?, normal?, distance?, height? }",
        requirements: [
            RouteRequirement::OpenProject,
            RouteRequirement::ActiveWorld,
            RouteRequirement::EnginePackage("acacia-terrain3d"),
        ],
        refresh: [],
        notes: [
            "Read-only query served from the published editor snapshot and project import store.",
            "Holes in the terrain are never reported as hits.",
        ],
    }
}

#[cfg(feature = "routes")]
const PACKAGE_ROUTES: PackageRouteGroup = PackageRouteGroup {
    order: 23,
    routes: ROUTES,
};

#[cfg(feature = "routes")]
const UNDOABLE_TERRAIN3D_ROUTES: UndoableRoutes = UndoableRoutes(&[api::EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH]);

#[cfg(feature = "routes")]
pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PACKAGE_ROUTES);
    registry.add(UNDOABLE_TERRAIN3D_ROUTES);
}
