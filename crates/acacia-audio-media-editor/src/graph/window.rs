//! The audio graph window: what the shared graph panel has no control for. It
//! creates a blank graph, points a selected node at a clip by path, and auditions
//! the open graph, following each edit while it plays.

use std::time::{Duration, Instant};

use acacia_audio_source_graph::authoring::AudioGraphDescriptorKeys as Keys;
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::ui::{UIEventId, UIEventPhase};
use acacia_editor_rs::{EditorContext, EditorGui, EditorWindow, WindowHandle, editor_window, json};
use acacia_graph::GraphSourceDocument;
use acacia_graph_editor::routes::api as graph_api;

use crate::preview::graph::{Audition, AuditionProgram, GraphAuditionError, compile_audition};
use acacia_audio_session_editor::document::{action_text, host};

acacia_editor_rs::package_asset!("graph/graph.html");

const DOCUMENT: &str = "package://acacia-audio/graph/graph.html";
const NEW_NAME: &str = "graph-new-name";
const NEW_EMPTY: &str = "graph-new-empty";
const CLIP_PATH: &str = "graph-clip-path";
const SET_CLIP: &str = "graph-set-clip";
const STATUS: &str = "graph-status";
const AUDITION_START: &str = "graph-audition-start";
const AUDITION_STOP: &str = "graph-audition-stop";
const AUDITION_STATUS: &str = "graph-audition-status";

/// How often a running audition looks for an edit of the open graph.
const FOLLOW_EVERY: Duration = Duration::from_millis(100);

/// An audition, and the source of the open graph it last took.
struct Following {
    audition: Audition,
    source_hash: String,
    looked_at: Instant,
}

#[derive(Default)]
pub struct AudioGraphWindow {
    gui: Option<EditorGui<Self>>,
    new_name: String,
    clip_path: String,
    following: Option<Following>,
}

#[editor_window(id = "acacia-audio.graph", title = "Audio Graph", category = "Audio")]
impl EditorWindow for AudioGraphWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        gui.on_action(NEW_NAME, |window, _, action| {
            if let Some(text) = action_text(&action)? {
                window.new_name = text;
            }
            Ok(())
        })?;
        gui.on_action(CLIP_PATH, |window, _, action| {
            if let Some(text) = action_text(&action)? {
                window.clip_path = text;
            }
            Ok(())
        })?;
        button(gui, NEW_EMPTY, |window| {
            super::create_empty_graph(window.new_name.trim())
                .map(|_| ())
                .map_err(|error| error.to_string())
        })?;
        button(gui, SET_CLIP, |window| set_selected_clip(window.clip_path.trim()))?;
        button(gui, AUDITION_START, |window| window.start_audition())?;
        button(gui, AUDITION_STOP, |window| {
            window.following = None;
            Ok(())
        })?;
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Some(gui) = self.gui.clone() {
            self.follow_open_graph();
            // A window that is not presenting has nowhere to say it.
            let _ = show(&gui, AUDITION_STATUS, &self.audition_status());
        }
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.following = None;
        Ok(())
    }
}

impl AudioGraphWindow {
    fn audition_status(&self) -> String {
        self.following
            .as_ref()
            .map_or_else(|| "Stopped.".to_owned(), |run| run.audition.status())
    }

    fn start_audition(&mut self) -> Result<(), String> {
        self.following = None;
        if !in_edit_mode() {
            return Err("Auditions wait while the game plays.".to_owned());
        }
        let open = open_graph()?.ok_or("Open an Audio Graph to audition it.")?;
        let audition = Audition::start().map_err(|error| error.to_string())?;
        submit(&audition, &open.asset);
        self.following = Some(Following {
            audition,
            source_hash: open.source_hash,
            looked_at: Instant::now(),
        });
        Ok(())
    }

    /// Hand each new version of the open graph to the audition, and give up the
    /// output when the game takes it.
    fn follow_open_graph(&mut self) {
        let Some(run) = &mut self.following else {
            return;
        };
        if run.looked_at.elapsed() < FOLLOW_EVERY {
            return;
        }
        run.looked_at = Instant::now();
        if !in_edit_mode() {
            self.following = None;
            return;
        }
        let Ok(Some(open)) = open_graph() else {
            return;
        };
        if open.source_hash != run.source_hash {
            submit(&run.audition, &open.asset);
            run.source_hash = open.source_hash;
        }
    }
}

/// A button whose failure shows in the window's status line.
fn button(
    gui: &EditorGui<AudioGraphWindow>,
    id: &str,
    run: fn(&mut AudioGraphWindow) -> Result<(), String>,
) -> Result<(), acacia_editor_rs::EditorGuiError> {
    gui.on_action(id, move |window, gui, action| {
        if action.event.what() != (UIEventId::Click, UIEventPhase::End) {
            return Ok(());
        }
        let message = run(window).err().unwrap_or_default();
        show(gui, STATUS, &message)?;
        Ok(())
    })
}

fn show(gui: &EditorGui<AudioGraphWindow>, id: &str, text: &str) -> Result<(), acacia_editor_rs::UIPresentationError> {
    let Some(presentation) = gui.presentation()? else {
        return Ok(());
    };
    if let Some(element) = presentation.find_element(id)? {
        presentation.set_text(element, text)?;
    }
    Ok(())
}

fn in_edit_mode() -> bool {
    EditorContext::current()
        .and_then(|context| context.invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({})))
        .is_ok_and(|state| state.as_str() == Some("Edit"))
}

struct OpenGraph {
    asset: String,
    source_hash: String,
    /// The node the graph panel has selected, if a node is what it has.
    selected_node: Option<String>,
}

fn open_graph() -> Result<Option<OpenGraph>, String> {
    let snapshot = EditorContext::current()
        .and_then(|context| context.invoke(graph_api::AUTHORING_GRAPH_SNAPSHOT, json!({})))
        .map_err(|error| error.to_string())?;
    let text = |value: &serde_json::Value| value.as_str().map(ToString::to_string);
    let (Some(asset), Some(source_hash)) = (text(&snapshot["assetId"]), text(&snapshot["sourceHash"])) else {
        return Ok(None);
    };
    let primary = &snapshot["view"]["primary"];
    let selected_node = (primary["kind"].as_str() == Some("node"))
        .then(|| text(&primary["id"]))
        .flatten();
    Ok(Some(OpenGraph {
        asset,
        source_hash,
        selected_node,
    }))
}

/// Point the selected node's `clip` property at the asset imported from `path`.
fn set_selected_clip(path: &str) -> Result<(), String> {
    let node = open_graph()?
        .and_then(|open| open.selected_node)
        .ok_or("Select a node in the graph first.")?;
    let asset = host::asset_at_path(path)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("No asset at '{path}'."))?;
    EditorContext::current()
        .and_then(|context| {
            context.invoke(
                graph_api::AUTHORING_GRAPH_SET_NODE_PROPERTY,
                json!({
                    "node": node,
                    "property": Keys::property("clip"),
                    "value": asset.id,
                }),
            )
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Give `audition` the saved source of `asset`. What cannot play is its reason
/// to keep what it has.
fn submit(audition: &Audition, asset: &str) {
    match program_of(asset) {
        Ok(program) => audition.submit(program),
        Err(reason) => audition.refuse(reason),
    }
}

fn program_of(asset: &str) -> Result<AuditionProgram, String> {
    let bytes = host::read_bytes(asset).map_err(|error| error.to_string())?;
    let source = GraphSourceDocument::parse(&bytes).map_err(|error| error.to_string())?;
    let context = EditorContext::current().map_err(|error| error.to_string())?;
    let root = context.project_root().ok_or("This editor has no project open.")?;
    compile_audition(&source.into_graph(), |key| {
        let info = host::asset(key)?.ok_or_else(|| GraphAuditionError::MissingAsset { key: key.to_owned() })?;
        Ok(root.join(info.path))
    })
    .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../tests/graph_window.rs"]
mod tests;
