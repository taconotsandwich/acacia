//! Editor routes for 2D skeletal rig, constraint, off-thread mesh-baking,
//! stroke-coalesced weight-painting/FFD authoring, per-channel Bezier curves,
//! and isolated clip preview scrubbing (`acacia-animation2d`).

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
    EDITOR_SESSION_ANIMATION2D_SET_CLIP_CHANNEL_KEYS => SetClipChannelKeys {
        api: "Acacia.Editor.Session.Animation2D.SetClipChannelKeys",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Commit edited scalar keyframe times, values, and span curves onto one AnimationClip2D channel.",
        arguments: [
            ("assetId", "string", true, "Target AnimationClip2D asset id."),
            ("timelineIndex", "integer", true, "Timeline index in [[timelines]]."),
            ("channelIndex", "integer", true, "Scalar channel index within the timeline's key values."),
            ("keys", "list<object>", true, "Ascending channel keyframes [{ time, value, curve }]."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: ["Preserves sibling channel values and records one undo step."],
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
    EDITOR_SESSION_ANIMATION2D_CONFIGURE_AUTHORING_TOOL => ConfigureAuthoringTool {
        api: "Acacia.Editor.Session.Animation2D.ConfigureAuthoringTool",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Configure active 2D viewport authoring mode, guides, brush parameters, and target assets.",
        arguments: [
            ("openedAssetId", "string", false, "Optional 2D asset id opened into the authoring window."),
            ("mode", "string", false, "Tool mode: inspect, bone_move, weight_brush, or ffd_drag."),
            ("nodeId", "string", false, "Optional 2D world node id; defaults to the selected node."),
            ("skeletonAssetId", "string", false, "Active Skeleton2D asset id."),
            ("skinAssetId", "string", false, "Active Skin2D asset id."),
            ("clipAssetId", "string", false, "Active AnimationClip2D asset id."),
            ("selectedBone", "integer", false, "Selected bone index for gizmo, brush, and weight heatmap."),
            ("clearSelectedBone", "boolean", false, "Clears the selected bone when true."),
            ("slot", "integer", false, "Target slot index."),
            ("attachment", "string", false, "Target attachment name."),
            ("vertexIndex", "integer", false, "Target mesh vertex index for FFD."),
            ("brushRadius", "number", false, "Weight brush radius (> 0)."),
            ("brushStrength", "number", false, "Weight brush strength in [-1, 1] (negative removes weight)."),
            ("pixelsPerUnit", "number", false, "Pixels per world unit (> 0)."),
            ("showMeshWireframe", "boolean", false, "Whether World View draws mesh wireframe guides."),
            ("timelineIndex", "integer", false, "Selected clip timeline lane index."),
            ("channelIndex", "integer", false, "Selected scalar channel index."),
            ("scrubTime", "number", false, "Playhead / FFD key timestamp in seconds (>= 0)."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Inspector, RefreshTarget::Viewport],
        notes: ["Publishes SkeletonViewportOverlayState2D on snapshot.extensions."],
    }
    EDITOR_SESSION_ANIMATION2D_CLOSE_AUTHORING_TOOL => CloseAuthoringTool {
        api: "Acacia.Editor.Session.Animation2D.CloseAuthoringTool",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Close the active 2D skeleton authoring preview and clear its viewport overlay.",
        arguments: [],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Inspector, RefreshTarget::Viewport],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION2D_START_SPRITE_MESH_BAKE => StartSpriteMeshBake {
        api: "Acacia.Editor.Session.Animation2D.StartSpriteMeshBake",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Start an off-thread 2D sprite silhouette mesh bake and bone auto-weighting job.",
        arguments: [
            ("skinAssetId", "string", true, "Target Skin2D or Skeleton2D asset id."),
            ("slot", "integer", true, "Destination slot index."),
            ("attachment", "string", true, "Destination mesh attachment entry name."),
            ("spriteSource", "string", true, "Project sprite/image path or asset id."),
            ("alphaThreshold", "integer", false, "Minimum opaque alpha in 1..=255."),
            ("simplifyTolerance", "number", false, "Contour RDP epsilon in pixels (>= 0)."),
            ("interiorGridSpacing", "number", false, "Optional interior Steiner spacing in pixels (0 disables)."),
            ("pixelsPerUnit", "number", false, "Pixels per world unit (> 0)."),
            ("maxInfluences", "integer", false, "Max bone influences per vertex in 1..=4."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Inspector],
        notes: ["Runs contour extraction, CDT triangulation, and auto-weights off the session thread."],
    }
    EDITOR_SESSION_ANIMATION2D_POLL_SPRITE_MESH_BAKE => PollSpriteMeshBake {
        api: "Acacia.Editor.Session.Animation2D.PollSpriteMeshBake",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Poll and commit any finished off-thread 2D sprite mesh bake onto the session.",
        arguments: [],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Viewport, RefreshTarget::History],
        notes: ["Commits one undoable edit on completion or records any MeshBakeError."],
    }
    EDITOR_SESSION_ANIMATION2D_SCRUB_CLIP_PREVIEW => ScrubClipPreview {
        api: "Acacia.Editor.Session.Animation2D.ScrubClipPreview",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Scrub the isolated side-effect-free 2D skeletal clip preview to a timestamp.",
        arguments: [
            ("clipAssetId", "string", false, "Optional AnimationClip2D asset id to preview."),
            ("time", "number", true, "Playhead timestamp in seconds (>= 0)."),
        ],
        result: "command result",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [RefreshTarget::Inspector, RefreshTarget::Viewport],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION2D_INSPECT_AUTHORING_STATE => InspectAuthoringState {
        api: "Acacia.Editor.Session.Animation2D.InspectAuthoringState",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Read the current 2D authoring tool configuration, bones, attachments, bake status, and preview.",
        arguments: [
            ("sinceRevision", "integer", false, "Optional last seen session revision; omits unchanged payload."),
        ],
        result: "object: current 2D skeleton authoring tool state",
        requirements: [RouteRequirement::EnginePackage("acacia-animation2d")],
        refresh: [],
        notes: [],
    }
}

const UNDOABLE_ANIMATION2D_ROUTES: UndoableRoutes = UndoableRoutes(&[
    api::EDITOR_SESSION_ANIMATION2D_ADD_BONE,
    api::EDITOR_SESSION_ANIMATION2D_REPARENT_BONE,
    api::EDITOR_SESSION_ANIMATION2D_SET_BONE_SETUP,
    api::EDITOR_SESSION_ANIMATION2D_UPSERT_CONSTRAINT,
    api::EDITOR_SESSION_ANIMATION2D_PAINT_WEIGHT_STROKE,
    api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_KEY_CURVE,
    api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_CHANNEL_KEYS,
    api::EDITOR_SESSION_ANIMATION2D_EDIT_FFD_DEFORM,
    api::EDITOR_SESSION_ANIMATION2D_POLL_SPRITE_MESH_BAKE,
]);

const PACKAGE_ROUTES: PackageRouteGroup = PackageRouteGroup {
    order: 121,
    routes: ROUTES,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PACKAGE_ROUTES);
    registry.add(UNDOABLE_ANIMATION2D_ROUTES);
}
