/// A live-only request that acts on the running window's renderer / play state
/// rather than a generic editor host route.
pub(super) enum LiveRoute {
    /// Capture a live editor view surface as a PNG (optionally at a requested size).
    RenderFrame {
        surface: LiveSurface,
        width: Option<u32>,
        height: Option<u32>,
    },
    /// Drive the visible Game View play path.
    GameViewPlay(PlayAction),
    /// Insert text into the visible Game View runtime input stream.
    GameViewSendText(String),
    /// Drive held keys in the visible Game View runtime input stream.
    GameViewSendInput(Result<Vec<String>, String>),
    /// Inspect the visible Game View runtime input state after native UI events.
    GameViewInputState,
    /// Select a dock panel in the running editor window.
    DockSelectPanel(String),
    /// Start the visible editor's asynchronous Build Scripts job.
    BuildScripts,
    /// Reload scripts in the visible play backend.
    ScriptReload,
    /// Select the project asset at a registry-relative path, repainting every
    /// selection-driven surface (Inspector, Assets, Timeline) exactly as a click
    /// in the asset browser would. Lets a headless driver populate the
    /// selection-gated panels without synthetic input.
    SelectAsset { path: String },
    /// Preview the selected timeline at scrub time `time` (seconds) in the live
    /// viewport and return the resulting frame -- the headless twin of dragging
    /// the playhead. Mirrors a `SelectAsset` (to choose the timeline) followed by
    /// a scrub, so a driver can capture the previewed pose without synthetic input.
    ScrubTimeline { time: f32 },
}

#[derive(Clone, Copy)]
pub(super) enum LiveSurface {
    Viewport,
    GameView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlayAction {
    Enter,
    Stop,
    Pause,
    Resume,
    Step,
    State,
    Invalid,
}

/// Recognize the live-only routes by `api`, pulling their arguments out of the
/// already-framed request line. Returns `None` for every generic host route, which
/// the caller then dispatches normally.
pub(super) fn parse_live_route(line: &str) -> Option<LiveRoute> {
    let value = serde_json::from_str::<serde_json::Value>(line).ok()?;
    if value
        .get("protocolVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(acacia_editor::host::EDITOR_PROTOCOL_V1)
    {
        return None;
    }
    let api = value.get("api")?.as_str()?;
    let args = value.get("arguments");
    let arg_u32 = |key: &str| {
        args.and_then(|a| a.get(key))
            .and_then(serde_json::Value::as_u64)
            .map(|v| v as u32)
    };
    let arg_str = |key: &str| {
        args.and_then(|a| a.get(key))
            .and_then(serde_json::Value::as_str)
    };
    let arg_string_vec = |route: &str, key: &str| -> Result<Vec<String>, String> {
        let Some(value) = args.and_then(|a| a.get(key)) else {
            return Ok(Vec::new());
        };
        if let Some(text) = value.as_str() {
            return Ok(vec![text.to_string()]);
        }
        if let Some(values) = value.as_array() {
            let mut out = Vec::with_capacity(values.len());
            for value in values {
                let Some(text) = value.as_str() else {
                    return Err(format!(
                        "{route} '{key}' must be a string or array of strings."
                    ));
                };
                out.push(text.to_string());
            }
            return Ok(out);
        }
        Err(format!(
            "{route} '{key}' must be a string or array of strings."
        ))
    };
    match api {
        "Acacia.Editor.Viewport.RenderFrame" => Some(LiveRoute::RenderFrame {
            surface: LiveSurface::Viewport,
            width: arg_u32("width"),
            height: arg_u32("height"),
        }),
        "Acacia.Editor.GameView.RenderFrame" => Some(LiveRoute::RenderFrame {
            surface: LiveSurface::GameView,
            width: arg_u32("width"),
            height: arg_u32("height"),
        }),
        "Acacia.Editor.GameView.Play" => {
            let Some(action) = args.and_then(|a| a.get("action")) else {
                return Some(LiveRoute::GameViewPlay(PlayAction::State));
            };
            let action = match action.as_str() {
                Some("state") => PlayAction::State,
                Some("enter") => PlayAction::Enter,
                Some("stop") => PlayAction::Stop,
                Some("pause") => PlayAction::Pause,
                Some("resume") => PlayAction::Resume,
                Some("step") => PlayAction::Step,
                _ => PlayAction::Invalid,
            };
            Some(LiveRoute::GameViewPlay(action))
        }
        "Acacia.Editor.GameView.SendText" => Some(LiveRoute::GameViewSendText(
            arg_str("text").unwrap_or("").to_string(),
        )),
        "Acacia.Editor.GameView.SendInput" => Some(LiveRoute::GameViewSendInput(arg_string_vec(
            "GameView.SendInput",
            "keys",
        ))),
        "Acacia.Editor.GameView.InputState" => Some(LiveRoute::GameViewInputState),
        "Acacia.Editor.Dock.SelectPanel" => Some(LiveRoute::DockSelectPanel(
            arg_str("panel").unwrap_or("").to_string(),
        )),
        "Acacia.Editor.Build.BuildScripts" => Some(LiveRoute::BuildScripts),
        "Acacia.Editor.Scripting.ReloadScripts" => Some(LiveRoute::ScriptReload),
        "Acacia.Editor.Live.SelectAsset" => {
            let path = args
                .and_then(|a| a.get("path"))
                .and_then(serde_json::Value::as_str)?
                .to_string();
            Some(LiveRoute::SelectAsset { path })
        }
        "Acacia.Editor.Live.ScrubTimeline" => {
            if args.is_some_and(|arguments| arguments.get("t").is_some()) {
                return None;
            }
            let time = args
                .and_then(|a| a.get("time"))
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0) as f32;
            Some(LiveRoute::ScrubTimeline { time })
        }
        _ => None,
    }
}
