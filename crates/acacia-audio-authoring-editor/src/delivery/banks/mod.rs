//! The banks window: the project's content groups and what they close over,
//! what loading one costs, and what the game playing now holds resident.

mod groups;
mod residency;

use std::cell::Cell;
use std::rc::Rc;

use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{
    EditorContext, EditorEventKind, EditorGui, EditorWindow, Value, WindowHandle, editor_window, json,
};

use acacia_audio_session_editor::document::{action_text, host};
use acacia_audio_session_editor::live::LiveLink;
use groups::{CatalogAsset, DeliveryPlan, content_groups};
use residency::{Residency, memory_line, residency_lines};

acacia_editor_rs::package_asset!("delivery/banks.html");

const DOCUMENT: &str = "package://acacia-audio/delivery/banks.html";
const STATUS: &str = "banks-status";
const GROUPS: &str = "banks-groups";
const MISSING: &str = "banks-missing";
const GROUP: &str = "banks-group";
const CLOSURE: &str = "banks-closure";
const BYTES: &str = "banks-bytes";
const RESIDENCY: &str = "banks-residency";
const MEMORY: &str = "banks-memory";
const FAILURES: &str = "banks-failures";
const LIVE: &str = "banks-live";

#[derive(Default)]
pub struct AudioBanksWindow {
    gui: Option<EditorGui<Self>>,
    group: String,
    bytes: String,
    message: String,
    plan: DeliveryPlan,
    residency: Residency,
    live: Option<LiveLink>,
    live_shown: String,
    /// The project's assets may have moved since the plan was read.
    project_changed: Rc<Cell<bool>>,
    subscription: Option<u64>,
    /// The document has yet to show the window's state.
    stale: bool,
}

#[editor_window(id = "acacia-audio.banks", title = "Audio Banks", category = "Audio")]
impl EditorWindow for AudioBanksWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        gui.on_action(GROUP, |window, _, action| {
            if let Some(text) = action_text(action)? {
                window.group = text.trim().to_owned();
                window.stale = true;
            }
            Ok(())
        })?;
        gui.on_action(BYTES, |window, _, action| {
            if let Some(text) = action_text(action)? {
                window.bytes = text;
            }
            Ok(())
        })?;
        button(gui, "banks-refresh", |window| {
            window.plan = read_plan()?;
            Ok(())
        })?;
        button(gui, "banks-load", Self::load)?;
        button(gui, "banks-pin", |window| {
            window
                .residency
                .set_pinned(&window.group, true)
                .map_err(|error| error.to_string())
        })?;
        button(gui, "banks-unpin", |window| {
            window
                .residency
                .set_pinned(&window.group, false)
                .map_err(|error| error.to_string())
        })?;
        button(gui, "banks-retain", |window| {
            window
                .residency
                .retain(&window.group)
                .map_err(|error| error.to_string())
        })?;
        button(gui, "banks-release", |window| {
            window
                .residency
                .release(&window.group)
                .map_err(|error| error.to_string())
        })?;
        button(gui, "banks-unload", |window| {
            window
                .residency
                .unload(&window.group)
                .map_err(|error| error.to_string())
        })?;
        button(gui, "banks-set-limit", |window| {
            window
                .residency
                .set_limit(window.parsed_bytes()?)
                .map_err(|error| error.to_string())
        })?;
        button(gui, "banks-trim", |window| {
            window.residency.trim(window.parsed_bytes()?);
            Ok(())
        })?;
        let changed = self.project_changed.clone();
        self.subscription = Some(
            EditorContext::current()?
                .events
                .subscribe(EditorEventKind::AssetsChanged, move |_| changed.set(true))?,
        );
        self.live = Some(LiveLink::shared()?);
        self.project_changed.set(true);
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        if self.project_changed.replace(false) {
            match read_plan() {
                Ok(plan) => self.plan = plan,
                Err(error) => self.message = error,
            }
            self.stale = true;
        }
        self.show_live(&gui)?;
        if self.stale {
            self.present(&gui)?;
        }
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.live = None;
        if let Some(subscription) = self.subscription.take() {
            EditorContext::current()?.events.unsubscribe(subscription);
        }
        Ok(())
    }
}

impl AudioBanksWindow {
    fn load(&mut self) -> Result<(), String> {
        let closure = self
            .plan
            .group(&self.group)
            .ok_or_else(|| format!("The project declares no content group '{}'.", self.group))?;
        self.residency
            .load(closure, |asset| Ok(host::read_bytes(&asset.id)?))
            .map_err(|error| error.to_string())
    }

    fn parsed_bytes(&self) -> Result<u64, String> {
        self.bytes
            .trim()
            .parse()
            .map_err(|_| format!("'{}' is not a number of bytes.", self.bytes))
    }

    fn present(&mut self, gui: &EditorGui<Self>) -> Result<(), acacia_editor_rs::EditorDomError> {
        // No canvas yet: try again on a later frame.
        let Some(doc) = gui.document()? else {
            return Ok(());
        };
        // Loading the document takes frames: try again on a later one.
        if doc.get_element_by_id(STATUS)?.is_none() {
            return Ok(());
        }
        for (id, text) in [
            (STATUS, self.message.clone()),
            (GROUPS, self.plan.summary()),
            (MISSING, self.plan.missing_lines()),
            (CLOSURE, self.plan.closure_lines(&self.group)),
            (RESIDENCY, residency_lines(&self.residency.banks())),
            (MEMORY, memory_line(self.residency.memory())),
            (FAILURES, self.residency.failure_lines()),
        ] {
            if let Some(element) = doc.get_element_by_id(id)? {
                element.set_text_content(&text)?;
            }
        }
        self.stale = false;
        Ok(())
    }

    /// What the game holds, once it has said something new.
    fn show_live(&mut self, gui: &EditorGui<Self>) -> Result<(), acacia_editor_rs::EditorDomError> {
        let Some(live) = &self.live else {
            return Ok(());
        };
        live.update();
        let line = match live.observation() {
            Some(seen) => format!(
                "Game: {}\n{}",
                memory_line(seen.snapshot.sample_memory),
                residency_lines(&seen.snapshot.banks)
            ),
            None => "No game is playing.".to_owned(),
        };
        if line == self.live_shown {
            return Ok(());
        }
        let Some(doc) = gui.document()? else {
            return Ok(());
        };
        if let Some(element) = doc.get_element_by_id(LIVE)? {
            element.set_text_content(&line)?;
            self.live_shown = line;
        }
        Ok(())
    }
}

/// A button whose failure shows in the window's status line.
fn button(
    gui: &EditorGui<AudioBanksWindow>,
    id: &str,
    run: fn(&mut AudioBanksWindow) -> Result<(), String>,
) -> Result<(), acacia_editor_rs::EditorGuiError> {
    gui.on_action(id, move |window, gui, action| {
        if action.event_type() != "click" {
            return Ok(());
        }
        window.message = run(window).err().unwrap_or_default();
        window.stale = true;
        window.present(gui)?;
        Ok(())
    })
}

fn read_plan() -> Result<DeliveryPlan, String> {
    let context = EditorContext::current().map_err(|error| error.to_string())?;
    let root = context.project_root().ok_or_else(|| "No project is open.".to_owned())?;
    let summary = context
        .invoke(api::EDITOR_SESSION_APPLICATION_SUMMARY, json!({}))
        .map_err(|error| error.to_string())?;
    let project_name = summary["projectName"]
        .as_str()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "Open project has no manifest name.".to_owned())?;
    let manifest = std::fs::read_to_string(root.join(format!("{project_name}.acaprj")))
        .map_err(|error| error.to_string())?;
    let catalog = context
        .invoke(api::EDITOR_SESSION_ASSETS_SEARCH, json!({}))
        .map_err(|error| error.to_string())?;
    let assets = catalog["assets"].as_array().map_or(&[][..], Vec::as_slice);
    let groups = content_groups(&manifest).map_err(|error| error.to_string())?;
    DeliveryPlan::resolve(groups, |id| Ok(catalog_asset(&context, assets, id)?)).map_err(|error| error.to_string())
}

/// The asset `id` of the catalog `assets`, with what the last import found it
/// needs. The route for one asset answers an error for an id it does not hold,
/// and a label may name one.
fn catalog_asset(
    context: &EditorContext,
    assets: &[Value],
    id: &str,
) -> Result<Option<CatalogAsset>, acacia_editor_rs::EditorContextError> {
    let Some(asset) = assets.iter().find(|asset| asset["id"].as_str() == Some(id)) else {
        return Ok(None);
    };
    let reply = context.invoke(api::EDITOR_SESSION_ASSETS_GET_DEPENDENCIES, json!({ "id": id }))?;
    let dependencies = reply["directDependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .collect();
    let text = |key: &str| asset[key].as_str().unwrap_or_default().to_owned();
    Ok(Some(CatalogAsset {
        id: id.to_owned(),
        name: text("name"),
        path: text("path"),
        dependencies,
    }))
}

#[cfg(test)]
#[path = "../../tests/delivery/banks.rs"]
mod tests;
