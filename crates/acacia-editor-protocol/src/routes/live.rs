use std::collections::BTreeMap;

use crate::EditorHostValue;

use super::{LiveRoute, Route, RouteArgumentError, RouteSpec, validate_argument_shape, validate_argument_types};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlayAction {
    Enter,
    Stop,
    Pause,
    Resume,
    Step,
    State,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimelineScrubAction {
    Begin { time: f32 },
    Update { time: f32 },
    End,
}

/// A bake of the open world.
#[derive(Clone, Debug, PartialEq)]
pub enum LightingBakeAction {
    Reflections,
    Scene { profile: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum LiveArguments {
    BuildPlayer(crate::build::PlayerBuildCall),
    ViewportRenderFrame {
        width: Option<u32>,
        height: Option<u32>,
    },
    GameViewRenderFrame {
        width: Option<u32>,
        height: Option<u32>,
    },
    GameViewPlay(PlayAction),
    GameViewSendText(String),
    GameViewSendInput(Vec<String>),
    GameViewInputState,
    DockSelectPanel(String),
    BuildScripts,
    LightingBake(LightingBakeAction),
    ReloadScripts,
    SelectAsset(String),
    TimelineScrub(TimelineScrubAction),
    SetElementImage {
        canvas: u64,
        element: u64,
        image: Option<crate::assets::EditorImageWire>,
    },
}

pub fn validate_live_arguments(
    spec: &RouteSpec,
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<LiveArguments, RouteArgumentError> {
    validate_argument_shape(spec, arguments)?;
    let Route::Live(route) = spec.route else {
        return Err(RouteArgumentError::NotLive { api: spec.api });
    };
    match route {
        LiveRoute::BuildPlayer => {
            validate_argument_types(spec, arguments)?;
            crate::build::PlayerBuildCall::parse(arguments).map(LiveArguments::BuildPlayer)
        }
        LiveRoute::ViewportRenderFrame => {
            let (width, height) = render_frame_size(arguments)?;
            Ok(LiveArguments::ViewportRenderFrame { width, height })
        }
        LiveRoute::GameViewRenderFrame => {
            let (width, height) = render_frame_size(arguments)?;
            Ok(LiveArguments::GameViewRenderFrame { width, height })
        }
        LiveRoute::GameViewPlay => {
            let action = match optional_string(arguments, "action")?.as_deref() {
                None | Some("state") => PlayAction::State,
                Some("enter") => PlayAction::Enter,
                Some("stop") => PlayAction::Stop,
                Some("pause") => PlayAction::Pause,
                Some("resume") => PlayAction::Resume,
                Some("step") => PlayAction::Step,
                Some(action) => {
                    return Err(RouteArgumentError::InvalidPlayAction {
                        action: action.to_owned(),
                    });
                }
            };
            Ok(LiveArguments::GameViewPlay(action))
        }
        LiveRoute::GameViewSendText => Ok(LiveArguments::GameViewSendText(required_string(arguments, "text")?)),
        LiveRoute::GameViewSendInput => Ok(LiveArguments::GameViewSendInput(string_list(arguments, "keys")?)),
        LiveRoute::GameViewInputState => Ok(LiveArguments::GameViewInputState),
        LiveRoute::DockSelectPanel => Ok(LiveArguments::DockSelectPanel(required_string(arguments, "panel")?)),
        LiveRoute::BuildScripts => Ok(LiveArguments::BuildScripts),
        LiveRoute::BakeReflectionProbes => Ok(LiveArguments::LightingBake(LightingBakeAction::Reflections)),
        LiveRoute::BakeSceneLighting => Ok(LiveArguments::LightingBake(LightingBakeAction::Scene {
            profile: optional_string(arguments, "profile")?,
        })),
        LiveRoute::ReloadScripts => Ok(LiveArguments::ReloadScripts),
        LiveRoute::SelectAsset => Ok(LiveArguments::SelectAsset(required_string(arguments, "path")?)),
        LiveRoute::TimelineScrub => {
            let action = required_string(arguments, "action")?;
            let action = match action.as_str() {
                "begin" => TimelineScrubAction::Begin {
                    time: scrub_time(arguments)?,
                },
                "update" => TimelineScrubAction::Update {
                    time: scrub_time(arguments)?,
                },
                "end" => {
                    if arguments.contains_key("time") {
                        return Err(RouteArgumentError::UnexpectedTimelineScrubTime);
                    }
                    TimelineScrubAction::End
                }
                action => {
                    return Err(RouteArgumentError::InvalidTimelineScrubAction {
                        action: action.to_owned(),
                    });
                }
            };
            Ok(LiveArguments::TimelineScrub(action))
        }
        LiveRoute::UIEditorElementSetImage => {
            let canvas = required_u64(arguments, "canvas")?;
            let element = required_u64(arguments, "element")?;
            let image = optional_element_image(arguments)?;
            Ok(LiveArguments::SetElementImage { canvas, element, image })
        }
    }
}

fn required_string(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &'static str,
) -> Result<String, RouteArgumentError> {
    let value =
        optional_string(arguments, name)?.ok_or(RouteArgumentError::MissingStringArgument { argument: name })?;
    if value.is_empty() {
        return Err(RouteArgumentError::EmptyStringArgument { argument: name });
    }
    Ok(value)
}

fn optional_string(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &'static str,
) -> Result<Option<String>, RouteArgumentError> {
    match arguments.get(name) {
        None => Ok(None),
        Some(EditorHostValue::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(RouteArgumentError::ExpectedStringArgument { argument: name }),
    }
}

fn optional_u32(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &'static str,
) -> Result<Option<u32>, RouteArgumentError> {
    match arguments.get(name) {
        None => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .map(Some)
            .ok_or(RouteArgumentError::ExpectedU32Argument { argument: name }),
    }
}

fn required_u64(arguments: &BTreeMap<String, EditorHostValue>, name: &'static str) -> Result<u64, RouteArgumentError> {
    arguments
        .get(name)
        .and_then(EditorHostValue::as_u64)
        .ok_or(RouteArgumentError::ExpectedU64Argument { argument: name })
}

fn optional_element_image(
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<Option<crate::assets::EditorImageWire>, RouteArgumentError> {
    let Some(value) = arguments.get("image") else {
        return Ok(None);
    };
    if matches!(value, EditorHostValue::Null) {
        return Ok(None);
    }
    let EditorHostValue::Object(fields) = value else {
        return Err(RouteArgumentError::InvalidElementImageArgument);
    };
    let width = fields
        .get("width")
        .and_then(EditorHostValue::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or(RouteArgumentError::InvalidElementImageArgument)?;
    let height = fields
        .get("height")
        .and_then(EditorHostValue::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or(RouteArgumentError::InvalidElementImageArgument)?;
    let pixels_base64 = fields
        .get("pixelsBase64")
        .and_then(EditorHostValue::as_str)
        .filter(|text| !text.is_empty())
        .ok_or(RouteArgumentError::InvalidElementImageArgument)?
        .to_owned();
    crate::assets::validate_editor_image_size(width, height)?;
    Ok(Some(crate::assets::EditorImageWire {
        width,
        height,
        pixels_base64,
    }))
}

fn render_frame_size(
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<(Option<u32>, Option<u32>), RouteArgumentError> {
    let width = optional_u32(arguments, "width")?;
    let height = optional_u32(arguments, "height")?;
    match (width, height) {
        (Some(width), Some(height)) if (1..=4096).contains(&width) && (1..=4096).contains(&height) => {
            Ok((Some(width), Some(height)))
        }
        (Some(_), Some(_)) => Err(RouteArgumentError::RenderFrameDimensionsOutOfRange),
        (None, None) => Ok((None, None)),
        _ => Err(RouteArgumentError::RenderFrameDimensionsIncomplete),
    }
}

fn string_list(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &'static str,
) -> Result<Vec<String>, RouteArgumentError> {
    match arguments.get(name) {
        None => Ok(Vec::new()),
        Some(EditorHostValue::String(value)) if value.is_empty() => Ok(Vec::new()),
        Some(EditorHostValue::String(value)) => Ok(vec![value.clone()]),
        Some(EditorHostValue::List(values)) => values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_string)
                    .ok_or(RouteArgumentError::ExpectedStringListElement { argument: name })
            })
            .collect(),
        Some(_) => Err(RouteArgumentError::ExpectedStringOrList { argument: name }),
    }
}

fn scrub_time(arguments: &BTreeMap<String, EditorHostValue>) -> Result<f32, RouteArgumentError> {
    let time = arguments
        .get("time")
        .and_then(EditorHostValue::as_f64)
        .ok_or(RouteArgumentError::MissingTimelineScrubTime)?;
    if !time.is_finite() || time < 0.0 || time > f32::MAX as f64 {
        return Err(RouteArgumentError::InvalidTimelineScrubTime);
    }
    Ok(time as f32)
}
