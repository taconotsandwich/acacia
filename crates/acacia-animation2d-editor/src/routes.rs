//! Editor routes for 2D skeletal rig, constraint, mesh-baking, and
//! stroke-coalesced weight-painting authoring (`acacia-animation2d`).

use acacia_editor_protocol::routes::{PackageRouteGroup, RefreshTarget, RouteRequirement, undoable::UndoableRoutes};

acacia_editor_protocol::route_group! {
    pub enum Animation2DRoute in "acacia-animation2d";
    pub static ROUTES;
    EDITOR_SESSION_ANIMATION2D_ADD_BONE => AddBone {
        api: "Acacia.Editor.Session.Animation2D.AddBone",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Append a new bone to an authored 2D skeleton document.",
        arguments: [
            ("assetId", "string", true, "Target Skeleton2D asset id."),
            ("name", "string", true, "Unique bone name."),
            ("parent", "integer", false, "Optional parent bone index."),
            ("length", "number", false, "Rest bone length (>= 0)."),
            ("position", "list<number>", false, "Setup local position [x, y]."),
            ("rotation", "number", false, "Setup local rotation in radians."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: ["Rejects duplicate bone names and out-of-range parents before touching disk."],
    }
    EDITOR_SESSION_ANIMATION2D_REPARENT_BONE => ReparentBone {
        api: "Acacia.Editor.Session.Animation2D.ReparentBone",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Reparent a bone in an authored 2D skeleton document, rejecting cycles.",
        arguments: [
            ("assetId", "string", true, "Target Skeleton2D asset id."),
            ("boneIndex", "integer", true, "Bone index to reparent."),
            ("parent", "integer", false, "New parent bone index, or omitted for root."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: ["Refuses self-parenting and descendant cycles."],
    }
    EDITOR_SESSION_ANIMATION2D_SET_BONE_SETUP => SetBoneSetup {
        api: "Acacia.Editor.Session.Animation2D.SetBoneSetup",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Update a bone's setup TRS, shear, length, or inherit mode on an authored Skeleton2D.",
        arguments: [
            ("assetId", "string", true, "Target Skeleton2D asset id."),
            ("boneIndex", "integer", true, "Bone index to update."),
            ("position", "list<number>", false, "Setup local position [x, y]."),
            ("rotation", "number", false, "Setup local rotation in radians."),
            ("scale", "list<number>", false, "Setup local scale [sx, sy]."),
            ("shear", "list<number>", false, "Setup local shear [shx, shy] in radians."),
            ("length", "number", false, "Rest bone length (>= 0)."),
            (
                "inherit",
                "string",
                false,
                "BoneInheritMode name (normal, only_translation, \
                 no_rotation_or_reflection, no_scale, no_scale_or_reflection)."
            ),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION2D_UPSERT_CONSTRAINT => UpsertConstraint {
        api: "Acacia.Editor.Session.Animation2D.UpsertConstraint",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Insert or update an IK, Transform, Path, or Physics constraint on an authored Skeleton2D.",
        arguments: [
            ("assetId", "string", true, "Target Skeleton2D asset id."),
            ("kind", "string", true, "Constraint kind: ik, transform, path, or physics."),
            ("constraint", "object", true, "Constraint definition table."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: ["Validates bone and slot indices and 2-bone IK parent-child hierarchy before writing."],
    }
    EDITOR_SESSION_ANIMATION2D_PAINT_WEIGHT_STROKE => PaintWeightStroke {
        api: "Acacia.Editor.Session.Animation2D.PaintWeightStroke",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Commit one coalesced vertex weight-painting stroke onto a Skin2D or Skeleton2D mesh attachment.",
        arguments: [
            ("assetId", "string", true, "Target Skin2D or Skeleton2D asset id."),
            ("slot", "integer", true, "Slot index holding the mesh attachment."),
            ("attachment", "string", true, "Mesh attachment entry name."),
            ("boneIndex", "integer", true, "Target bone index receiving brush weight."),
            ("samples", "list<object>", true, "Coalesced stroke dabs [{ position: [x, y], radius, strength }]."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: [
            "Records exactly one undo step for the entire stroke and \
             normalizes per-vertex influences strongest-first.",
        ],
    }
    EDITOR_SESSION_ANIMATION2D_SET_CLIP_KEY_CURVE => SetClipKeyCurve {
        api: "Acacia.Editor.Session.Animation2D.SetClipKeyCurve",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Set linear, stepped, or per-channel cubic Bezier \
                      [cx1, cy1, cx2, cy2] tangents on an AnimationClip2D keyframe.",
        arguments: [
            ("assetId", "string", true, "Target AnimationClip2D asset id."),
            ("timelineIndex", "integer", true, "Timeline index in [[timelines]]."),
            ("keyIndex", "integer", true, "Keyframe index in [[timelines.keys]]."),
            ("curve", "any", true, "Curve mode: \"linear\", \"stepped\", [cx1, cy1, cx2, cy2], or list of 4-tuples."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: ["Validates monotonic time handles t0 <= cx1 <= t1 and t0 <= cx2 <= t1 before touching disk."],
    }
    EDITOR_SESSION_ANIMATION2D_EDIT_FFD_DEFORM => EditFfdDeform {
        api: "Acacia.Editor.Session.Animation2D.EditFfdDeform",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Commit a sparse FFD vertex delta edit onto an AnimationClip2D deform timeline key.",
        arguments: [
            ("assetId", "string", true, "Target AnimationClip2D asset id."),
            ("slot", "integer", true, "Slot index holding the deformable attachment."),
            ("attachment", "string", true, "Attachment name."),
            ("keyTime", "number", true, "Keyframe timestamp in seconds (>= 0)."),
            ("vertexIndex", "integer", true, "Target mesh vertex index."),
            ("delta", "list<number>", true, "Vertex offset delta [dx, dy]."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: ["Coalesces or inserts the sparse FFD keyframe and records one undo step."],
    }
}

const UNDOABLE_ANIMATION2D_ROUTES: UndoableRoutes = UndoableRoutes(&[
    api::EDITOR_SESSION_ANIMATION2D_ADD_BONE,
    api::EDITOR_SESSION_ANIMATION2D_REPARENT_BONE,
    api::EDITOR_SESSION_ANIMATION2D_SET_BONE_SETUP,
    api::EDITOR_SESSION_ANIMATION2D_UPSERT_CONSTRAINT,
    api::EDITOR_SESSION_ANIMATION2D_PAINT_WEIGHT_STROKE,
    api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_KEY_CURVE,
    api::EDITOR_SESSION_ANIMATION2D_EDIT_FFD_DEFORM,
]);

const PACKAGE_ROUTES: PackageRouteGroup = PackageRouteGroup {
    order: 121,
    routes: ROUTES,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PACKAGE_ROUTES);
    registry.add(UNDOABLE_ANIMATION2D_ROUTES);
}
