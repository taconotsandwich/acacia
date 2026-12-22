use std::fmt;

/// Failure validating or parsing the arguments of an editor route request.
#[derive(Debug)]
pub enum RouteArgumentError {
    UnknownArgument {
        api: &'static str,
        argument: String,
    },
    MissingRequiredArgument {
        api: &'static str,
        argument: &'static str,
    },
    InvalidArgumentType {
        api: &'static str,
        argument: &'static str,
        expected: &'static str,
    },
    NotLive {
        api: &'static str,
    },
    MissingActiveToolViewportId,
    InvalidActiveToolValue,
    InvalidBuildSelection,
    InvalidBuildArguments(serde_json::Error),
    InvalidBuildProfileId,
    BuildProfileOverride,
    CleanBuildUnsupported,
    RunOverridesBuildProfile,
    InvalidBuildProfile(serde_json::Error),
    InvalidBuildOptions(serde_json::Error),
    InvalidPlayAction {
        action: String,
    },
    UnexpectedTimelineScrubTime,
    InvalidTimelineScrubAction {
        action: String,
    },
    MissingTimelineScrubTime,
    InvalidTimelineScrubTime,
    MissingStringArgument {
        argument: &'static str,
    },
    EmptyStringArgument {
        argument: &'static str,
    },
    ExpectedStringArgument {
        argument: &'static str,
    },
    ExpectedU32Argument {
        argument: &'static str,
    },
    RenderFrameDimensionsOutOfRange,
    RenderFrameDimensionsIncomplete,
    ExpectedStringListElement {
        argument: &'static str,
    },
    ExpectedStringOrList {
        argument: &'static str,
    },
}

impl fmt::Display for RouteArgumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument { api, argument } => {
                write!(f, "Route '{api}' does not accept argument '{argument}'.")
            }
            Self::MissingRequiredArgument { api, argument } => {
                write!(f, "Route '{api}' requires argument '{argument}'.")
            }
            Self::InvalidArgumentType {
                api,
                argument,
                expected,
            } => write!(f, "Route '{api}' needs argument '{argument}' to be {expected}."),
            Self::NotLive { api } => write!(f, "The editor services do not serve route '{api}'."),
            Self::MissingActiveToolViewportId => write!(f, "ActiveTool requires a non-empty viewport 'id'."),
            Self::InvalidActiveToolValue => write!(f, "ActiveTool 'value' must be a non-empty tool id."),
            Self::InvalidBuildSelection => f.write_str(
                "Build requires either a pipeline request \
                 (exactly one nonempty id or profile object, with optional options) \
                 or direct player build arguments.",
            ),
            Self::InvalidBuildArguments(source) => write!(f, "Invalid build arguments: {source}"),
            Self::InvalidBuildProfileId => {
                f.write_str("Build profile ids must end in -dev or -release, then -server for the server.")
            }
            Self::BuildProfileOverride => f.write_str(
                "A build profile may override only the output path, startup node and AOT choice of its \
                 target's platform profile.",
            ),
            Self::CleanBuildUnsupported => f.write_str("Clean builds are not supported by this build service."),
            Self::RunOverridesBuildProfile => {
                f.write_str("Run does not accept player profile overrides; build the profile separately.")
            }
            Self::InvalidBuildProfile(source) => write!(f, "Invalid build profile: {source}"),
            Self::InvalidBuildOptions(source) => write!(f, "Invalid build options: {source}"),
            Self::InvalidPlayAction { action } => {
                write!(
                    f,
                    "GameView.Play 'action' must be enter, stop, pause, resume, step, or state; got '{action}'."
                )
            }
            Self::UnexpectedTimelineScrubTime => write!(f, "TimelineScrub end does not accept 'time'."),
            Self::InvalidTimelineScrubAction { action } => {
                write!(
                    f,
                    "TimelineScrub 'action' must be begin, update, or end; got '{action}'."
                )
            }
            Self::MissingTimelineScrubTime => write!(f, "TimelineScrub begin/update requires numeric 'time'."),
            Self::InvalidTimelineScrubTime => {
                write!(f, "TimelineScrub 'time' must be a finite non-negative number.")
            }
            Self::MissingStringArgument { argument } => {
                write!(f, "Live route requires string argument '{argument}'.")
            }
            Self::EmptyStringArgument { argument } => {
                write!(f, "Live route requires non-empty string argument '{argument}'.")
            }
            Self::ExpectedStringArgument { argument } => {
                write!(f, "Live route argument '{argument}' must be a string.")
            }
            Self::ExpectedU32Argument { argument } => {
                write!(f, "Live route argument '{argument}' must be a u32.")
            }
            Self::RenderFrameDimensionsOutOfRange => {
                write!(f, "Live render frame dimensions must each be in 1..=4096.")
            }
            Self::RenderFrameDimensionsIncomplete => {
                write!(f, "Live render frame requires 'width' and 'height' together.")
            }
            Self::ExpectedStringListElement { argument } => {
                write!(f, "Live route argument '{argument}' must contain strings.")
            }
            Self::ExpectedStringOrList { argument } => {
                write!(
                    f,
                    "Live route argument '{argument}' must be a string or list of strings."
                )
            }
        }
    }
}

impl std::error::Error for RouteArgumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidBuildArguments(source)
            | Self::InvalidBuildProfile(source)
            | Self::InvalidBuildOptions(source) => Some(source),
            _ => None,
        }
    }
}
