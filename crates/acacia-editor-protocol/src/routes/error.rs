/// Failure validating or parsing the arguments of an editor route request.
#[derive(Debug, thiserror::Error)]
pub enum RouteArgumentError {
    #[error("Route '{api}' does not accept argument '{argument}'.")]
    UnknownArgument { api: &'static str, argument: String },
    #[error("Route '{api}' requires argument '{argument}'.")]
    MissingRequiredArgument { api: &'static str, argument: &'static str },
    #[error("Route '{api}' needs argument '{argument}' to be {expected}.")]
    InvalidArgumentType {
        api: &'static str,
        argument: &'static str,
        expected: &'static str,
    },
    #[error("The editor services do not serve route '{api}'.")]
    NotLive { api: &'static str },
    #[error("ActiveTool requires a non-empty viewport 'id'.")]
    MissingActiveToolViewportId,
    #[error("ActiveTool 'value' must be a non-empty tool id.")]
    InvalidActiveToolValue,
    #[error(
        "Build requires either a pipeline request \
         (exactly one nonempty id or profile object, with optional options) \
         or direct player build arguments."
    )]
    InvalidBuildSelection,
    #[error("Invalid build arguments: {0}")]
    InvalidBuildArguments(#[source] serde_json::Error),
    #[error("Build profile ids must end in -dev or -release, then -server for the server.")]
    InvalidBuildProfileId,
    #[error(
        "A build profile may override only the output path, startup node and AOT choice of its \
         target's platform profile."
    )]
    BuildProfileOverride,
    #[error("Clean builds are not supported by this build service.")]
    CleanBuildUnsupported,
    #[error("Run does not accept player profile overrides; build the profile separately.")]
    RunOverridesBuildProfile,
    #[error("Invalid build profile: {0}")]
    InvalidBuildProfile(#[source] serde_json::Error),
    #[error("Invalid build options: {0}")]
    InvalidBuildOptions(#[source] serde_json::Error),
    #[error("GameView.Play 'action' must be enter, stop, pause, resume, step, or state; got '{action}'.")]
    InvalidPlayAction { action: String },
    #[error("TimelineScrub end does not accept 'time'.")]
    UnexpectedTimelineScrubTime,
    #[error("TimelineScrub 'action' must be begin, update, or end; got '{action}'.")]
    InvalidTimelineScrubAction { action: String },
    #[error("TimelineScrub begin/update requires numeric 'time'.")]
    MissingTimelineScrubTime,
    #[error("TimelineScrub 'time' must be a finite non-negative number.")]
    InvalidTimelineScrubTime,
    #[error("Live route requires string argument '{argument}'.")]
    MissingStringArgument { argument: &'static str },
    #[error("Live route requires non-empty string argument '{argument}'.")]
    EmptyStringArgument { argument: &'static str },
    #[error("Live route argument '{argument}' must be a string.")]
    ExpectedStringArgument { argument: &'static str },
    #[error("Live route argument '{argument}' must be a u32.")]
    ExpectedU32Argument { argument: &'static str },
    #[error("Live route argument '{argument}' must be a u64.")]
    ExpectedU64Argument { argument: &'static str },
    #[error("Live route argument 'image' must be null or an object with width, height and pixelsBase64.")]
    InvalidElementImageArgument,
    #[error("{0}")]
    InvalidElementImage(#[from] crate::assets::EditorImageValidationError),
    #[error("Live render frame dimensions must each be in 1..=4096.")]
    RenderFrameDimensionsOutOfRange,
    #[error("Live render frame requires 'width' and 'height' together.")]
    RenderFrameDimensionsIncomplete,
    #[error("Live route argument '{argument}' must contain strings.")]
    ExpectedStringListElement { argument: &'static str },
    #[error("Live route argument '{argument}' must be a string or list of strings.")]
    ExpectedStringOrList { argument: &'static str },
}
