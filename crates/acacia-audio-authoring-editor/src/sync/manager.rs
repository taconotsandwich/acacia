//! The Game Syncs window: the project's states, switches, RTPCs and triggers, where
//! each is used, and a rename or scope change that reaches every document in one
//! undo step. It holds no state of its own: every list is read from the documents.

use std::cell::Cell;
use std::rc::Rc;

use acacia_audio::{AudioEvent, AudioStateGroup};
use acacia_editor_rs::ui::{UIEventId, UIEventPhase};
use acacia_editor_rs::{EditorContext, EditorEventKind, EditorGui, EditorWindow, WindowHandle, editor_window};

use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};
use acacia_audio_session_editor::document::{
    DocumentSession, FieldEdit, MIXER_SETTINGS_PATH, UndoGroup, action_text, host,
};

use super::catalog::{
    SYNC_KINDS, SyncEntry, SyncKind, check_rename, check_scope, index, matches_search, project_problems, resolve,
    set_scope, uses_of,
};
use super::modulator_form::{name_of, named};
use super::names::SyncTarget;
use acacia_audio_session_editor::catalog::{ProjectDocuments, STATE_GROUP_DATA_TYPE, project_documents};

const DOCUMENT: &str = "package://acacia-audio/sync/game_syncs.html";

const KIND: &str = "sync-manager-kind";
const SEARCH: &str = "sync-manager-search";
const NAME: &str = "sync-manager-name";
const VALUE: &str = "sync-manager-value";
const NEW_NAME: &str = "sync-manager-new-name";
const SCOPE: &str = "sync-manager-scope";
const RENAME: &str = "sync-manager-rename";
const SET_SCOPE: &str = "sync-manager-set-scope";
const UNDO: &str = "sync-manager-undo";
const REDO: &str = "sync-manager-redo";
const LIST: &str = "sync-manager-list";
const USES: &str = "sync-manager-uses";
const PROBLEMS: &str = "sync-manager-problems";
const STATUS: &str = "sync-manager-status";

acacia_editor_rs::package_asset!("sync/game_syncs.html");

/// A field of the form, as a text box's action reaches it.
type FormField = fn(&mut ManagerForm) -> &mut String;

/// The window's fields as typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ManagerForm {
    pub(super) kind: String,
    pub(super) search: String,
    pub(super) name: String,
    pub(super) value: String,
    pub(super) new_name: String,
    pub(super) scope: String,
}

impl ManagerForm {
    /// The kind the list is narrowed to. A blank field or `all` means every kind.
    fn kind(&self) -> Result<Option<SyncKind>, String> {
        match self.kind.trim() {
            "" | "all" => Ok(None),
            text => named(&SYNC_KINDS, "a kind", text).map(Some),
        }
    }

    /// What the name and value fields point at.
    pub(super) fn target(&self, entries: &[SyncEntry]) -> Result<SyncTarget, String> {
        resolve(entries, self.kind()?, self.name.trim(), self.value.trim())
    }

    /// The entries the kind and search fields leave, one line each.
    pub(super) fn list(&self, entries: &[SyncEntry]) -> Result<String, String> {
        let kind = self.kind()?;
        let lines: Vec<String> = entries
            .iter()
            .filter(|entry| kind.is_none_or(|kind| entry.kind == kind))
            .filter(|entry| matches_search(entry, &self.search))
            .map(entry_line)
            .collect();
        Ok(lines.join("\n"))
    }

    /// Where the name and value fields' sync is used, or why nothing is found.
    pub(super) fn usage(&self, documents: &ProjectDocuments, entries: &[SyncEntry]) -> String {
        if self.name.trim().is_empty() {
            return String::new();
        }
        let target = match self.target(entries) {
            Ok(target) => target,
            Err(message) => return message,
        };
        let lines: Vec<String> = uses_of(documents, &target)
            .into_iter()
            .map(|used| format!("{}: {}", used.path, used.site))
            .collect();
        if lines.is_empty() {
            return format!("No document uses '{}'.", target.name());
        }
        lines.join("\n")
    }
}

fn entry_line(entry: &SyncEntry) -> String {
    let mut line = format!("{} {}", name_of(&SYNC_KINDS, entry.kind), entry.name);
    if !entry.scope.is_empty() {
        line.push_str(&format!(" ({})", entry.scope));
    }
    if !entry.values.is_empty() {
        line.push_str(&format!(": {}", entry.values.join(", ")));
    }
    let uses = entry.uses.len();
    let noun = if uses == 1 { "use" } else { "uses" };
    line.push_str(&format!(", {uses} {noun}"));
    line
}

/// Change every event and state group, and edit the mixer, as one undo step, returning
/// how many documents changed. Every document is checked before the first is written, so a refusal leaves
/// the project and its undo history alone. A write that fails even so takes the step
/// back, so the project never holds a half-renamed sync.
fn write_everywhere(
    label: &str,
    change_event: impl Fn(&mut AudioEvent),
    change_group: impl Fn(&mut AudioStateGroup),
    mixer_edits: &[FieldEdit],
) -> Result<usize, String> {
    let nothing = |message: String| format!("Nothing changed: {message}");
    let mut documents = staged_documents(&change_event, &change_group).map_err(nothing)?;
    let group = UndoGroup::begin(label).map_err(|error| error.to_string())?;
    let mut written = 0;
    let outcome =
        save_all(&mut documents, label, &mut written).and_then(|()| save_mixer(mixer_edits, label, &mut written));
    group.end().map_err(|error| error.to_string())?;
    let Err(message) = outcome else {
        return Ok(written);
    };
    // An empty step is no step, and undoing it would undo what came before it.
    if written > 0 {
        host::undo().map_err(|error| error.to_string())?;
    }
    Err(nothing(message))
}

/// Every document the change reaches, staged and passing its checks.
fn staged_documents(
    change_event: &impl Fn(&mut AudioEvent),
    change_group: &impl Fn(&mut AudioStateGroup),
) -> Result<Vec<DocumentSession>, String> {
    let mut staged = Vec::new();
    for asset in host::assets_under("assets").map_err(|error| error.to_string())? {
        if !asset.path.ends_with(".acaciadata") {
            continue;
        }
        let located = |message: String| format!("{}: {message}", asset.path);
        let mut document =
            DocumentSession::open_asset(&asset.id, &asset.path).map_err(|error| located(error.to_string()))?;
        let change = match document.data_type() {
            EVENT_DATA_TYPE => document.stage::<AudioEvent>(change_event),
            STATE_GROUP_DATA_TYPE => document.stage::<AudioStateGroup>(change_group),
            _ => continue,
        };
        change.map_err(|error| located(error.to_string()))?;
        if !document.is_dirty() {
            continue;
        }
        check_staged(&document).map_err(located)?;
        staged.push(document);
    }
    Ok(staged)
}

/// Hold the staged text to the checks its save will run.
fn check_staged(document: &DocumentSession) -> Result<(), String> {
    let errors: Vec<String> = document
        .checked()
        .into_iter()
        .filter(|diagnostic| diagnostic.is_error())
        .map(|diagnostic| diagnostic.to_string())
        .collect();
    if errors.is_empty() {
        return Ok(());
    }
    Err(errors.join("; "))
}

fn save_all(documents: &mut [DocumentSession], label: &str, written: &mut usize) -> Result<(), String> {
    for document in documents {
        if !document.save(label).map_err(|error| error.to_string())? {
            let reasons: Vec<String> = document.diagnostics().iter().map(ToString::to_string).collect();
            return Err(format!("{}: {}", document.path(), reasons.join("; ")));
        }
        *written += 1;
    }
    Ok(())
}

fn save_mixer(edits: &[FieldEdit], label: &str, written: &mut usize) -> Result<(), String> {
    if edits.is_empty() {
        return Ok(());
    }
    let mut mixer = DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE)
        .map_err(|error| error.to_string())?;
    if !mixer.edit_fields(label, edits).map_err(|error| error.to_string())? {
        let reasons: Vec<String> = mixer.diagnostics().iter().map(ToString::to_string).collect();
        return Err(format!("{MIXER_SETTINGS_PATH}: {}", reasons.join("; ")));
    }
    *written += 1;
    Ok(())
}

#[derive(Default)]
pub struct GameSyncWindow {
    gui: Option<EditorGui<Self>>,
    form: ManagerForm,
    status: String,
    /// The documents as last read. None when the project has moved since.
    documents: Option<ProjectDocuments>,
    /// The project's files may have moved since the last update.
    project_changed: Rc<Cell<bool>>,
    subscriptions: Vec<u64>,
    /// The window has yet to show its lists.
    stale: bool,
}

#[editor_window(id = "acacia-audio.sync.game-syncs", title = "Game Syncs", category = "Audio")]
impl EditorWindow for GameSyncWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        let fields: [(&str, FormField); 6] = [
            (KIND, |form| &mut form.kind),
            (SEARCH, |form| &mut form.search),
            (NAME, |form| &mut form.name),
            (VALUE, |form| &mut form.value),
            (NEW_NAME, |form| &mut form.new_name),
            (SCOPE, |form| &mut form.scope),
        ];
        for (id, field) in fields {
            gui.on_action(id, move |window, gui, action| {
                if let Some(text) = action_text(&action).map_err(|error| error.to_string())? {
                    *field(&mut window.form) = text;
                    window.stale = true;
                    window.show(gui)?;
                }
                Ok(())
            })?;
        }
        button(gui, RENAME, Self::rename)?;
        button(gui, SET_SCOPE, Self::set_scope)?;
        button(gui, UNDO, |_, _| {
            host::undo()
                .map(|()| "Undone.".to_string())
                .map_err(|error| error.to_string())
        })?;
        button(gui, REDO, |_, _| {
            host::redo()
                .map(|()| "Redone.".to_string())
                .map_err(|error| error.to_string())
        })?;
        let events = EditorContext::current()?.events;
        for kind in [EditorEventKind::UndoChanged, EditorEventKind::AssetsChanged] {
            let changed = self.project_changed.clone();
            let id = events.subscribe(kind, move |_| changed.set(true))?;
            self.subscriptions.push(id);
        }
        self.stale = true;
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.project_changed.replace(false) {
            self.documents = None;
            self.stale = true;
        }
        if self.stale
            && let Some(gui) = self.gui.clone()
        {
            self.show(&gui)?;
        }
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let events = EditorContext::current()?.events;
        for id in self.subscriptions.drain(..) {
            events.unsubscribe(id);
        }
        Ok(())
    }
}

fn button(
    gui: &EditorGui<GameSyncWindow>,
    id: &str,
    run: fn(&mut GameSyncWindow, &EditorGui<GameSyncWindow>) -> Result<String, String>,
) -> Result<(), acacia_editor_rs::EditorGuiError> {
    gui.on_action(id, move |window, gui, action| {
        if action.event.what() != (UIEventId::Click, UIEventPhase::End) {
            return Ok(());
        }
        window.status = run(window, gui).unwrap_or_else(|message| message);
        window.stale = true;
        window.show(gui)?;
        Ok(())
    })
}

fn counted(documents: usize) -> String {
    match documents {
        1 => "1 document".to_string(),
        many => format!("{many} documents"),
    }
}

fn set_shown(
    gui: &EditorGui<GameSyncWindow>,
    id: &str,
    text: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let Some(presentation) = gui.presentation()? else {
        return Ok(());
    };
    let element = presentation
        .find_element(id)?
        .ok_or_else(|| format!("The Game Syncs document has no element '{id}'"))?;
    presentation.set_text(element, text)?;
    Ok(())
}

impl GameSyncWindow {
    /// Show the lists, once the document is up to take them.
    fn show(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(presentation) = gui.presentation()? else {
            return Ok(());
        };
        if !matches!(presentation.find_element(LIST), Ok(Some(_))) {
            return Ok(());
        }
        self.stale = false;
        if let Err(error) = self.present(gui) {
            set_shown(gui, STATUS, &error.to_string())?;
        }
        Ok(())
    }

    fn present(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let documents = match self.documents.take() {
            Some(documents) => documents,
            None => project_documents()?,
        };
        let entries = index(&documents);
        let list = self.form.list(&entries).unwrap_or_else(|message| message);
        set_shown(gui, LIST, &list)?;
        set_shown(gui, USES, &self.form.usage(&documents, &entries))?;
        set_shown(gui, PROBLEMS, &project_problems(&documents).join("\n"))?;
        set_shown(gui, STATUS, &self.status)?;
        self.documents = Some(documents);
        Ok(())
    }

    fn rename(&mut self, gui: &EditorGui<Self>) -> Result<String, String> {
        let documents = project_documents().map_err(|error| error.to_string())?;
        let entries = index(&documents);
        let target = self.form.target(&entries)?;
        let name = self.form.new_name.trim().to_string();
        check_rename(&documents, &entries, &target, &name)?;
        let old = target.name();
        let written = write_everywhere(
            &format!("Rename {old} to {name}"),
            |event| target.rename_event(event, &name),
            |group| target.rename_group(group, &name),
            &target.rename_mixer(&documents.mixer.bus_bindings, &name),
        )?;
        self.documents = None;
        // The fields follow the name, so the list and uses still show this sync.
        let (field, id) = if self.form.value.trim().is_empty() {
            (&mut self.form.name, NAME)
        } else {
            (&mut self.form.value, VALUE)
        };
        field.clone_from(&name);
        set_shown(gui, id, &name).map_err(|error| error.to_string())?;
        self.form.new_name.clear();
        set_shown(gui, NEW_NAME, "").map_err(|error| error.to_string())?;
        Ok(format!("Renamed '{old}' to '{name}' in {}.", counted(written)))
    }

    fn set_scope(&mut self, _gui: &EditorGui<Self>) -> Result<String, String> {
        let documents = project_documents().map_err(|error| error.to_string())?;
        let entries = index(&documents);
        let target = self.form.target(&entries)?;
        let scope = self.form.scope.trim();
        let flags = check_scope(&documents, &target, scope)?;
        let name = target.name();
        let written = write_everywhere(
            &format!("Set scope of {name} to {scope}"),
            |event| set_scope(event, name, flags),
            |_| {},
            &[],
        )?;
        self.documents = None;
        Ok(format!("'{name}' is {scope}: changed {}.", counted(written)))
    }
}

#[cfg(test)]
#[path = "../tests/sync/manager.rs"]
mod tests;
