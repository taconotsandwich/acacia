acacia_editor_protocol::route_group! {
    pub enum AnimationRoute in "acacia-animation3d";
    pub static ROUTES;
    EDITOR_SESSION_ANIMATION_INSPECT => Inspect {
        api: "Acacia.Editor.Session.Animation.Inspect",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Read what is animating: the running Play session, or else the open graph or sprite clip preview.",
        arguments: [],
        result: "object: { status: \"ok\", source, previewing, frame, animators, sprites, history } | { status: \"none\" } | { status: \"refused\", reason, detail }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: ["A source is named by a string that is only good for comparing with a later one."],
    }
    EDITOR_SESSION_ANIMATION_REVEAL_ENTRY => RevealEntry {
        api: "Acacia.Editor.Session.Animation.RevealEntry",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Show where a runtime entry was authored: its graph node or its asset.",
        arguments: [
            ("source", "string", true, "The source of the reading the entry came from."),
            ("target", "object", true, "The asset, or the graph, revision and node, the entry leads to."),
        ],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Graph],
        notes: ["An entry of a source that has ended, or of a graph revision the document has left, is refused and the view stays."],
    }
    EDITOR_SESSION_ANIMATION_OPEN_PREVIEW => OpenPreview {
        api: "Acacia.Editor.Session.Animation.OpenPreview",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Preview an animation graph from its import, replacing the open preview.",
        arguments: [
            ("graph", "string", false, "The asset id of the graph. The open Graph asset when absent."),
        ],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [],
        refresh: [],
        notes: ["A preview's clock moves only when it is stepped.", "A behavior graph is refused: its leaves run managed code, so it runs in Play."],
    }
    EDITOR_SESSION_ANIMATION_STEP_PREVIEW => StepPreview {
        api: "Acacia.Editor.Session.Animation.StepPreview",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Run the open animation preview one frame.",
        arguments: [
            ("delta", "number", true, "Seconds since the frame before."),
        ],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION_PLAY_PREVIEW_STATE => PlayPreviewState {
        api: "Acacia.Editor.Session.Animation.PlayPreviewState",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Play a state of a playback channel in the open animation preview.",
        arguments: [
            ("channel", "integer", true, "The channel, as an inspection names it."),
            ("state", "integer", true, "The index of the state in that channel."),
            ("fade", "number", false, "Seconds to blend from the pose shown. Cuts when absent."),
        ],
        result: "object: { status: \"ok\", handle } | { status: \"refused\", reason, detail }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION_INTERRUPT_PREVIEW => InterruptPreview {
        api: "Acacia.Editor.Session.Animation.InterruptPreview",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "End what the open animation preview plays. Its result reads Cancelled, and the preview stays open to read it.",
        arguments: [],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION_CLOSE_PREVIEW => ClosePreview {
        api: "Acacia.Editor.Session.Animation.ClosePreview",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "End the open animation preview.",
        arguments: [],
        result: "object: { status: \"ok\" }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION_SKELETON_BONES => SkeletonBones {
        api: "Acacia.Editor.Session.Animation.SkeletonBones",
        kind: Query,
        scope: Session,
        agent: true,
        description: "List the bones of the imported Skeleton3D referenced by a world node.",
        arguments: [
            ("node", "string NodeId", true, "World node id carrying a SkeletonRef."),
        ],
        result: "object: { status: \"ok\", skeleton, bones: [{ index, name, parent }] } \
            | { status: \"none\", reason, bones } \
            | { status: \"refused\", reason, detail, bones }",
        requirements: [],
        refresh: [],
        notes: [
            "Returns bones in skeleton index order with parent null for root bones.",
        ],
    }
}

const PACKAGE_ROUTES: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 120,
        routes: ROUTES,
    };

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PACKAGE_ROUTES);
}
