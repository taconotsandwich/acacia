use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.EditorApplication.Session" => route_descriptor(
            route,
            "query",
            "Return the current editor session/project summary.",
            Vec::new(),
            "object { projectPath, projectName, engineVersion, isDirty, playModeState }",
            Vec::new(),
        ),

        "Acacia.Editor.EditorApplication.PlayModeState" => route_descriptor(
            route,
            "query",
            "Return the current play mode state.",
            Vec::new(),
            "string: Edit | Playing | Paused",
            Vec::new(),
        ),

        "Acacia.Editor.EditorApplication.EnterPlayMode" => route_descriptor(
            route,
            "command",
            "Enter play mode for the editor session.",
            Vec::new(),
            "command result",
            vec!["With a runtime backend installed this loads the current world document into a live headless world and runs entry lifecycle; otherwise it only records the play-mode state transition."],
        ),

        "Acacia.Editor.EditorApplication.PausePlayMode" => route_descriptor(
            route,
            "command",
            "Pause play mode.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.EditorApplication.StepFrame" => route_descriptor(
            route,
            "command",
            "Advance play mode by one or more deterministic frames.",
            vec![route_arg(
                "frames",
                "u64",
                false,
                "Number of fixed-step frames to advance (default 1). Only used when a runtime backend is installed.",
            )],
            "command result",
            vec!["With a runtime backend installed this ticks the live world; otherwise it only records a state transition."],
        ),

        "Acacia.Editor.EditorApplication.ExitPlayMode" => route_descriptor(
            route,
            "command",
            "Exit play mode and return to edit state.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.EditorApplication.PlayStateSnapshot" => route_descriptor(
            route,
            "query",
            "Serialize the live play-mode world back to a node-file tree so an agent can read component values the simulation produced. Requires a runtime backend and an active play session.",
            Vec::new(),
            "object: serialized NodeFile { node_file, node: [..] }",
            vec!["Errors when no runtime backend is installed or no play session is active."],
        ),

        "Acacia.Editor.EditorApplication.SendCommand" => route_descriptor(
            route,
            "command",
            "Inject a string command into a live play session by writing a running script's public string field. The headless 'input' channel for command-driven games (e.g. feeding a chess move): the script reads the value on the next StepFrame. Requires a runtime backend and an active scripted play session.",
            vec![
                route_arg(
                    "script",
                    "string",
                    true,
                    "Script class name as it appears in the node scripts table (e.g. \"ChessGame\").",
                ),
                route_arg(
                    "field",
                    "string",
                    false,
                    "Public string field on the script to write (default \"Command\").",
                ),
                route_arg(
                    "value",
                    "string",
                    true,
                    "The command value delivered to the script (e.g. a UCI move \"e2e4\").",
                ),
            ],
            "command result",
            vec!["Errors when no backend/active session, or the script/field is unknown."],
        ),

        "Acacia.Editor.EditorApplication.SendInput" => route_descriptor(
            route,
            "command",
            "Drive the live play session's keyboard for the next frame — the headless 'input' channel for real-time, input-driven games. The backend feeds raw device state so a running script reads it through the normal Keyboard API (Keyboard.Current.IsPressed) on the next StepFrame; the agent is the player. State persists until the next call: hold a key by repeating it each step, release it by omitting it. Requires a runtime backend and an active scripted play session.",
            vec![route_arg(
                "keys",
                "list<string>",
                false,
                "Control names held this frame, e.g. [\"ArrowLeft\", \"Space\"] (matching the engine's Key enum). Empty or omitted releases all keys.",
            )],
            "command result",
            vec!["Errors when no backend or no active session accepts input."],
        ),

        "Acacia.Editor.EditorApplication.SendPointer" => route_descriptor(
            route,
            "command",
            "Drive the live play session's mouse for the next frame — the pointer counterpart to SendInput. Sets the cursor position and the held buttons so a running script reads them through the mouse control paths (Mouse/Position, Mouse/LeftButton) on the next StepFrame. State persists until the next call. Requires a runtime backend and an active scripted play session.",
            vec![
                route_arg("x", "number", true, "Cursor x position (viewport pixels)."),
                route_arg("y", "number", true, "Cursor y position (viewport pixels)."),
                route_arg(
                    "buttons",
                    "list<string>",
                    false,
                    "Buttons held this frame under Mouse/, e.g. [\"LeftButton\"]. Empty or omitted releases all buttons.",
                ),
            ],
            "command result",
            vec!["Errors when no backend or no active session accepts input."],
        ),

        "Acacia.Editor.EditorApplication.RenderFrame" => route_descriptor(
            route,
            "command",
            "Render the current world document to an image file offscreen (a headless screenshot) so an agent can see what it is building without a window. Requires a runtime backend with a GPU adapter; the active camera drives the view and clear color.",
            vec![
                route_arg(
                    "path",
                    "string",
                    true,
                    "Output image file to write (PNG, by extension).",
                ),
                route_arg(
                    "width",
                    "u64",
                    false,
                    "Image width in pixels (default 640).",
                ),
                route_arg(
                    "height",
                    "u64",
                    false,
                    "Image height in pixels (default 360).",
                ),
            ],
            "object: { path, width, height, nonBlank, meanLuma }",
            vec!["Errors when no runtime backend is installed or no GPU adapter is available."],
        ),

        "Acacia.Editor.EditorApplication.SaveCurrentWorld"
        | "Acacia.Editor.EditorApplication.SaveAll" => route_descriptor(
            route,
            "command",
            "Save the current world document.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.EditorApplication.RepaintAll" => route_descriptor(
            route,
            "command",
            "Record a repaint request.",
            Vec::new(),
            "no-op command result",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}
