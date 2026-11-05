use std::collections::BTreeMap;

use crate::EditorHostValue;

use super::{LiveRoute, RouteSpec, validate_argument_shape};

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

#[derive(Clone, Debug, PartialEq)]
pub enum LightingBakeAction {
    Reflections,
    Scene { profile: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum LiveArguments {
    BuildPipelineBuild(crate::build::BuildRequest),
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
    CancelJob(u64),
    ReloadScripts,
    SelectAsset(String),
    TimelineScrub(TimelineScrubAction),
}

pub fn validate_live_arguments(
    spec: &RouteSpec,
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<LiveArguments, String> {
    validate_argument_shape(spec, arguments)?;
    let route = spec
        .binding
        .live()
        .ok_or_else(|| format!("Route '{}' has no live binding.", spec.api))?;
    match route {
        LiveRoute::BuildPipelineBuild => {
            crate::build::BuildRequest::parse(arguments).map(LiveArguments::BuildPipelineBuild)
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
                    return Err(format!(
                        "GameView.Play 'action' must be enter, stop, pause, resume, step, or state; got '{action}'."
                    ));
                }
            };
            Ok(LiveArguments::GameViewPlay(action))
        }
        LiveRoute::GameViewSendText => Ok(LiveArguments::GameViewSendText(required_string(
            arguments, "text",
        )?)),
        LiveRoute::GameViewSendInput => Ok(LiveArguments::GameViewSendInput(string_list(
            arguments, "keys",
        )?)),
        LiveRoute::GameViewInputState => Ok(LiveArguments::GameViewInputState),
        LiveRoute::DockSelectPanel => Ok(LiveArguments::DockSelectPanel(required_string(
            arguments, "panel",
        )?)),
        LiveRoute::BuildScripts => Ok(LiveArguments::BuildScripts),
        LiveRoute::BakeReflectionProbes => {
            Ok(LiveArguments::LightingBake(LightingBakeAction::Reflections))
        }
        LiveRoute::BakeSceneLighting => {
            Ok(LiveArguments::LightingBake(LightingBakeAction::Scene {
                profile: optional_string(arguments, "profile")?,
            }))
        }
        LiveRoute::CancelJob => Ok(LiveArguments::CancelJob(
            arguments
                .get("id")
                .and_then(EditorHostValue::as_u64)
                .ok_or("Jobs.Cancel requires an unsigned job id.")?,
        )),
        LiveRoute::ReloadScripts => Ok(LiveArguments::ReloadScripts),
        LiveRoute::SelectAsset => Ok(LiveArguments::SelectAsset(required_string(
            arguments, "path",
        )?)),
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
                        return Err("TimelineScrub end does not accept 'time'.".to_string());
                    }
                    TimelineScrubAction::End
                }
                action => {
                    return Err(format!(
                        "TimelineScrub 'action' must be begin, update, or end; got '{action}'."
                    ));
                }
            };
            Ok(LiveArguments::TimelineScrub(action))
        }
    }
}

fn required_string(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Result<String, String> {
    let value = optional_string(arguments, name)?
        .ok_or_else(|| format!("Live route requires string argument '{name}'."))?;
    if value.is_empty() {
        return Err(format!(
            "Live route requires non-empty string argument '{name}'."
        ));
    }
    Ok(value)
}

fn optional_string(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Result<Option<String>, String> {
    match arguments.get(name) {
        None => Ok(None),
        Some(EditorHostValue::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("Live route argument '{name}' must be a string.")),
    }
}

fn optional_u32(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Result<Option<u32>, String> {
    match arguments.get(name) {
        None => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .map(Some)
            .ok_or_else(|| format!("Live route argument '{name}' must be a u32.")),
    }
}

fn render_frame_size(
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<(Option<u32>, Option<u32>), String> {
    let width = optional_u32(arguments, "width")?;
    let height = optional_u32(arguments, "height")?;
    match (width, height) {
        (Some(width), Some(height))
            if (1..=4096).contains(&width) && (1..=4096).contains(&height) =>
        {
            Ok((Some(width), Some(height)))
        }
        (Some(_), Some(_)) => {
            Err("Live render frame dimensions must each be in 1..=4096.".to_string())
        }
        (None, None) => Ok((None, None)),
        _ => Err("Live render frame requires 'width' and 'height' together.".to_string()),
    }
}

fn string_list(
    arguments: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Result<Vec<String>, String> {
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
                    .ok_or_else(|| format!("Live route argument '{name}' must contain strings."))
            })
            .collect(),
        Some(_) => Err(format!(
            "Live route argument '{name}' must be a string or list of strings."
        )),
    }
}

fn scrub_time(arguments: &BTreeMap<String, EditorHostValue>) -> Result<f32, String> {
    let time = arguments
        .get("time")
        .and_then(EditorHostValue::as_f64)
        .ok_or_else(|| "TimelineScrub begin/update requires numeric 'time'.".to_string())?;
    if !time.is_finite() || time < 0.0 || time > f32::MAX as f64 {
        return Err("TimelineScrub 'time' must be a finite non-negative number.".to_string());
    }
    Ok(time as f32)
}
