route_group! {
    pub enum AnimationRoute;
    pub static ROUTES;
    AUTHORING_ANIMATION_INSPECT => Inspect {
        api: "Acacia.Editor.Authoring.Animation.Inspect",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Animation(AnimationRoute::Inspect)),
        description: "Read what is animating: the running Play session, or else the open graph or sprite clip preview.",
        arguments: [],
        result: "object: { status: \"ok\", source, previewing, frame, animators, sprites, history } | { status: \"none\" } | { status: \"refused\", reason, detail }",
        requirements: [crate::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: ["A source is named by a string that is only good for comparing with a later one."],
    }
    AUTHORING_ANIMATION_REVEAL_ENTRY => RevealEntry {
        api: "Acacia.Editor.Authoring.Animation.RevealEntry",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Animation(AnimationRoute::RevealEntry)),
        description: "Show where a runtime entry was authored: its graph node or its asset.",
        arguments: [
            ("source", "string", true, "The source of the reading the entry came from."),
            ("target", "object", true, "The asset, or the graph, revision and node, the entry leads to."),
        ],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [crate::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [crate::routes::RefreshTarget::Graph],
        notes: ["An entry of a source that has ended, or of a graph revision the document has left, is refused and the view stays."],
    }
    AUTHORING_ANIMATION_OPEN_PREVIEW => OpenPreview {
        api: "Acacia.Editor.Authoring.Animation.OpenPreview",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Animation(AnimationRoute::OpenPreview)),
        description: "Preview an animation graph from its import, replacing the open preview.",
        arguments: [
            ("graph", "string", false, "The asset id of the graph. The open Graph asset when absent."),
        ],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-animation3d")],
        refresh: [],
        notes: ["A preview's clock moves only when it is stepped.", "A behavior graph is refused: its leaves run managed code, so it runs in Play."],
    }
    AUTHORING_ANIMATION_STEP_PREVIEW => StepPreview {
        api: "Acacia.Editor.Authoring.Animation.StepPreview",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Animation(AnimationRoute::StepPreview)),
        description: "Run the open animation preview one frame.",
        arguments: [
            ("delta", "number", true, "Seconds since the frame before."),
        ],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [crate::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: [],
    }
    AUTHORING_ANIMATION_PLAY_PREVIEW_STATE => PlayPreviewState {
        api: "Acacia.Editor.Authoring.Animation.PlayPreviewState",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Animation(AnimationRoute::PlayPreviewState)),
        description: "Play a state of a playback channel in the open animation preview.",
        arguments: [
            ("channel", "integer", true, "The channel, as an inspection names it."),
            ("state", "integer", true, "The index of the state in that channel."),
            ("fade", "number", false, "Seconds to blend from the pose shown. Cuts when absent."),
        ],
        result: "object: { status: \"ok\", handle } | { status: \"refused\", reason, detail }",
        requirements: [crate::routes::RouteRequirement::EnginePackage("acacia-animation3d")],
        refresh: [],
        notes: [],
    }
    AUTHORING_ANIMATION_INTERRUPT_PREVIEW => InterruptPreview {
        api: "Acacia.Editor.Authoring.Animation.InterruptPreview",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Animation(AnimationRoute::InterruptPreview)),
        description: "End what the open animation preview plays. Its result reads Cancelled, and the preview stays open to read it.",
        arguments: [],
        result: "object: { status: \"ok\" } | { status: \"refused\", reason, detail }",
        requirements: [crate::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: [],
    }
    AUTHORING_ANIMATION_CLOSE_PREVIEW => ClosePreview {
        api: "Acacia.Editor.Authoring.Animation.ClosePreview",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Animation(AnimationRoute::ClosePreview)),
        description: "End the open animation preview.",
        arguments: [],
        result: "object: { status: \"ok\" }",
        requirements: [crate::routes::RouteRequirement::AnyEnginePackage(&["acacia-animation2d", "acacia-animation3d"])],
        refresh: [],
        notes: [],
    }
}
