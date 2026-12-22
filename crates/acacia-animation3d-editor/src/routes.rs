acacia_editor_protocol::route_group! {
    pub enum AnimationRoute;
    pub static ROUTES;
    EDITOR_SESSION_ANIMATION_INSPECT => Inspect {
        api: "Acacia.Editor.Session.Animation.Inspect",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-animation3d", operation: "Inspect" })),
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
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-animation3d", operation: "RevealEntry" })),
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
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-animation3d", operation: "OpenPreview" })),
        description: "Preview an animation graph from its import, replacing the open preview.",
        arguments: [
            ("graph", "string", false, "The asset id of the graph. The open Graph asset when absent."),
        ],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-animation3d")],
        refresh: [],
        notes: ["A preview's clock moves only when it is stepped.", "A behavior graph is refused: its leaves run managed code, so it runs in Play."],
    }
    EDITOR_SESSION_ANIMATION_STEP_PREVIEW => StepPreview {
        api: "Acacia.Editor.Session.Animation.StepPreview",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-animation3d", operation: "StepPreview" })),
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
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-animation3d", operation: "PlayPreviewState" })),
        description: "Play a state of a playback channel in the open animation preview.",
        arguments: [
            ("channel", "integer", true, "The channel, as an inspection names it."),
            ("state", "integer", true, "The index of the state in that channel."),
            ("fade", "number", false, "Seconds to blend from the pose shown. Cuts when absent."),
        ],
        result: "object: { status: \"ok\", handle } | { status: \"refused\", reason, detail }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-animation3d")],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_ANIMATION_INTERRUPT_PREVIEW => InterruptPreview {
        api: "Acacia.Editor.Session.Animation.InterruptPreview",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-animation3d", operation: "InterruptPreview" })),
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
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-animation3d", operation: "ClosePreview" })),
        description: "End the open animation preview.",
        arguments: [],
        result: "object: { status: \"ok\" }",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: [],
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
