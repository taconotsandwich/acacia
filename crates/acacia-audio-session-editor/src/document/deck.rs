//! A window's deck: the document it has open, the panel showing it, and the
//! chrome every panel document carries.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use acacia_editor_rs::ui::presentation::{UiActionEvent, UiCollectionField, UiCollectionRecord};
use acacia_editor_rs::ui::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId, UiValueData};

use acacia_editor_rs::{EditorContext, EditorEventKind, EditorGui, EditorWindow, EditorWindows};
use acacia_editor_rs::{UiPresentation, WindowHandle};

use super::DocumentError;
use super::check::Diagnostic;
use super::panel::{AudioPanel, PanelHost, PanelRegistration, action_text, panels_for};
use super::session::{DocumentSession, SyncOutcome};

const TITLE: &str = "audio-doc-title";
const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const RELOAD: &str = "audio-doc-reload";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const PANELS: &str = "audio-doc-panels";
const PANEL_OPTION: &str = "audio-doc-panel";
const CURRENT_PANEL: &str = "audio-doc-current-panel";
const CLOSE: &str = "audio-doc-close";

/// The elements every panel document carries, under these ids, which the deck
/// keeps. A package document cannot link a shared component file, so each
/// document repeats this block.
pub const CHROME_ACTIONS: [&str; 10] = [
    TITLE,
    STATUS,
    DIAGNOSTICS,
    SAVE,
    RELOAD,
    UNDO,
    REDO,
    PANELS,
    PANEL_OPTION,
    CLOSE,
];

struct Mounted {
    registration: &'static PanelRegistration,
    panel: Box<dyn AudioPanel>,
}

#[derive(Default)]
pub struct DocumentDeck {
    session: Option<DocumentSession>,
    mounted: Option<Mounted>,
    /// The mounted panel has yet to present the session's text.
    pending: bool,
    /// The chrome has yet to show the session's state.
    stale_chrome: bool,
    /// The project's files may have moved since the last update.
    project_changed: Rc<Cell<bool>>,
    subscriptions: Vec<u64>,
    /// The document to show when the session closes.
    home: Option<&'static str>,
}

/// Callback run by [`DocumentDeck::on_hub_button`].
pub type HubButtonAction<T> = fn(&mut T, &EditorGui<T>) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;

impl DocumentDeck {
    /// Binds an editable text field `id` to store typed strings via `write`.
    pub fn bind_text<T: EditorWindow>(
        gui: &EditorGui<T>,
        id: &str,
        write: fn(&mut T, String),
    ) -> Result<(), DocumentError> {
        gui.on_action(id, move |window, _, action| {
            if let Some(text) = action_text(&action).map_err(|error| error.to_string())? {
                write(window, text);
            }
            Ok(())
        })
        .map_err(DocumentError::Editor)
    }

    /// Binds a hub button `id`, showing any returned error in `status_id`.
    pub fn on_hub_button<T: EditorWindow>(
        gui: &EditorGui<T>,
        id: &str,
        status_id: &'static str,
        run: HubButtonAction<T>,
    ) -> Result<(), DocumentError> {
        gui.on_action(id, move |window, gui, action| {
            if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
                return Ok(());
            }
            let message = run(window, gui)
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default();
            let Some(presentation) = gui.presentation()? else {
                return Ok(());
            };
            if let Some(status) = presentation.find_element(status_id)? {
                presentation.set_text(status, &message)?;
            }
            Ok(())
        })
        .map_err(DocumentError::Editor)
    }

    /// Binds a hub button `id` that opens window `W`, reporting errors in `status_id`.
    pub fn on_open_window<T: EditorWindow, W: EditorWindow>(
        gui: &EditorGui<T>,
        id: &str,
        status_id: &'static str,
    ) -> Result<(), DocumentError> {
        Self::on_hub_button(gui, id, status_id, |_, _| {
            EditorWindows::open::<W>()?;
            Ok(())
        })
    }

    /// Creates a new document asset via [`super::session::create_asset`] and opens it in `self`.
    pub fn create_and_open(
        &mut self,
        gui: &EditorGui<impl EditorWindow>,
        name: &str,
        text: &str,
        label: &str,
    ) -> Result<(), DocumentError> {
        let (id, path) = super::session::create_asset(name, text, label)?;
        self.open_asset(gui, &id, &path)
    }

    /// Opens `asset` using a stored optional GUI, reporting `missing_gui` when absent.
    pub fn open_asset_for<T: EditorWindow>(
        &mut self,
        gui: Option<&EditorGui<T>>,
        missing_gui: &str,
        asset: &str,
        path: &str,
    ) -> Result<(), DocumentError> {
        let gui = gui.ok_or_else(|| DocumentError::MissingGui(missing_gui.into()))?;
        self.open_asset(gui, asset, path)
    }

    /// Saves changes and updates the window's dirty flag.
    pub fn save_and_mark(&mut self, window: &WindowHandle) -> Result<(), DocumentError> {
        self.save_changes()?;
        window
            .properties_mut()
            .map_err(DocumentError::Editor)?
            .has_unsaved_changes = self.is_dirty();
        Ok(())
    }

    /// Route the chrome's actions, and those of every registered panel, to
    /// the deck `deck` finds on the window. Call once from `create_gui`.
    pub fn attach<T: EditorWindow>(
        &mut self,
        gui: &EditorGui<T>,
        home: Option<&'static str>,
        deck: fn(&mut T) -> &mut DocumentDeck,
    ) -> Result<(), DocumentError> {
        self.home = home;
        for id in [SAVE, RELOAD, UNDO, REDO, CLOSE] {
            gui.on_action(id, move |window, gui, action| {
                if action.event.what() == (UiEventId::Click, UiEventPhase::End) {
                    deck(window).chrome(gui, id).map_err(|error| error.to_string())?;
                }
                Ok(())
            })
            .map_err(DocumentError::Editor)?;
        }
        gui.on_action(PANELS, move |window, gui, action| {
            // A selection reports its position as one change and its keys as another.
            if action.event.changed() == Some(UiPropertyId::SELECTED_INDEX)
                && let Ok(UiActionPayloadData::Value(value)) = action.event.payload.data()
                && let Ok(UiValueData::Integer(index)) = value.data()
            {
                deck(window)
                    .choose_panel(gui, index)
                    .map_err(|error| error.to_string())?;
            }
            Ok(())
        })
        .map_err(DocumentError::Editor)?;
        let actions: BTreeSet<&str> = acacia_editor_protocol::editor_registry()
            .entries::<PanelRegistration>()
            .iter()
            .flat_map(|panel| panel.actions.iter().copied())
            .collect();
        for id in actions {
            gui.on_action(id, move |window, gui, action| {
                deck(window)
                    .panel_action(gui, action)
                    .map_err(|error| error.to_string())
            })
            .map_err(DocumentError::Editor)?;
        }
        self.subscribe()
    }

    fn subscribe(&mut self) -> Result<(), DocumentError> {
        let events = EditorContext::current().map_err(DocumentError::Editor)?.events;
        for kind in [EditorEventKind::UndoChanged, EditorEventKind::AssetsChanged] {
            let changed = self.project_changed.clone();
            let id = events
                .subscribe(kind, move |_| changed.set(true))
                .map_err(DocumentError::Editor)?;
            self.subscriptions.push(id);
        }
        Ok(())
    }

    /// Stop listening for project changes. Call from `on_closed`.
    pub fn detach(&mut self) -> Result<(), DocumentError> {
        let events = EditorContext::current().map_err(DocumentError::Editor)?.events;
        for id in self.subscriptions.drain(..) {
            events.unsubscribe(id);
        }
        Ok(())
    }

    pub fn session(&self) -> Option<&DocumentSession> {
        self.session.as_ref()
    }

    pub fn is_dirty(&self) -> bool {
        self.session.as_ref().is_some_and(DocumentSession::is_dirty)
    }

    /// Show the asset `id` from `path`, through the first panel of its data
    /// type. An unsaved edit in the open document stays, and refuses this.
    pub fn open_asset<T: EditorWindow>(
        &mut self,
        gui: &EditorGui<T>,
        id: &str,
        path: &str,
    ) -> Result<(), DocumentError> {
        if !self.can_replace_session() {
            return Ok(());
        }
        self.open(gui, DocumentSession::open_asset(id, path)?)
    }

    /// Show the settings of `category` from the file at `path`.
    pub fn open_settings<T: EditorWindow>(
        &mut self,
        gui: &EditorGui<T>,
        category: &str,
        path: &str,
        data_type: &str,
    ) -> Result<(), DocumentError> {
        if !self.can_replace_session() {
            return Ok(());
        }
        self.open(gui, DocumentSession::open_settings(category, path, data_type)?)
    }

    /// Save the unsaved edit, for a window closing with one. It stays unsaved
    /// when the document's checks refuse it.
    pub fn save_changes(&mut self) -> Result<(), DocumentError> {
        if let Some(session) = &mut self.session {
            let label = format!("Save {}", session.path());
            session.save(&label)?;
            self.stale_chrome = true;
        }
        Ok(())
    }

    fn can_replace_session(&mut self) -> bool {
        let Some(session) = self.session.as_mut().filter(|session| session.is_dirty()) else {
            return true;
        };
        session.clear_diagnostics();
        session.report(Diagnostic::error(
            None,
            "Save or undo the unsaved edit before opening another document.",
        ));
        self.stale_chrome = true;
        false
    }

    fn open<T: EditorWindow>(&mut self, gui: &EditorGui<T>, session: DocumentSession) -> Result<(), DocumentError> {
        let first = panels_for(session.data_type()).into_iter().next();
        let registration = first.ok_or_else(|| DocumentError::NoPanelForDataType {
            data_type: session.data_type().into(),
        })?;
        self.session = Some(session);
        self.mount(gui, registration)
    }

    fn mount<T: EditorWindow>(
        &mut self,
        gui: &EditorGui<T>,
        registration: &'static PanelRegistration,
    ) -> Result<(), DocumentError> {
        gui.load(registration.document).map_err(DocumentError::Editor)?;
        self.mounted = Some(Mounted {
            registration,
            panel: (registration.make)(),
        });
        self.pending = true;
        gui.request_repaint().map_err(DocumentError::Editor)?;
        self.present(gui)
    }

    /// Catch up with the project and the mounted document. Call from
    /// `on_update`: a document loaded since the last update mounts between
    /// callbacks, so only here can the panel first reach it.
    pub fn update<T: EditorWindow>(&mut self, gui: &EditorGui<T>, window: &WindowHandle) -> Result<(), DocumentError> {
        if self.project_changed.replace(false) {
            self.sync();
        }
        if self.pending || self.stale_chrome {
            self.present(gui)?;
        }
        self.poll_panel(gui)?;
        if let Ok(mut properties) = window.properties_mut() {
            properties.has_unsaved_changes = self.is_dirty();
        }
        Ok(())
    }

    fn poll_panel<T: EditorWindow>(&mut self, gui: &EditorGui<T>) -> Result<(), DocumentError> {
        let news = self.mounted.as_mut().and_then(|mounted| mounted.panel.poll());
        let Some((id, text)) = news else {
            return Ok(());
        };
        let Some(presentation) = self.presentation(gui)? else {
            return Ok(());
        };
        if let Ok(Some(element)) = presentation.find_element(id) {
            let _ = presentation.set_text(element, &text);
        }
        let _ = gui.request_repaint();
        Ok(())
    }

    fn sync(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        self.stale_chrome = true;
        match session.sync() {
            Ok(SyncOutcome::Reloaded) => self.pending = true,
            Ok(SyncOutcome::Unchanged | SyncOutcome::Conflict) => {}
            Err(error) => session.report(Diagnostic::warning(None, error.to_string())),
        }
    }

    /// The presentation of the mounted panel's document, once it is up. A
    /// window with no canvas yet has none; a failing GUI returns an error.
    fn presentation<T: EditorWindow>(&self, gui: &EditorGui<T>) -> Result<Option<UiPresentation>, DocumentError> {
        let Some(mounted) = &self.mounted else {
            return Ok(None);
        };
        let Some(presentation) = gui.presentation().map_err(DocumentError::Editor)? else {
            return Ok(None);
        };
        if presentation
            .find_element(mounted.registration.landmark)
            .ok()
            .flatten()
            .is_none()
        {
            return Ok(None);
        }
        Ok(Some(presentation))
    }

    fn present<T: EditorWindow>(&mut self, gui: &EditorGui<T>) -> Result<(), DocumentError> {
        let Some(presentation) = self.presentation(gui)? else {
            return Ok(());
        };
        let (Some(session), Some(mounted)) = (&mut self.session, &mut self.mounted) else {
            return Ok(());
        };
        if std::mem::take(&mut self.pending) {
            if let Err(error) = list_panels(&presentation, session.data_type(), mounted) {
                session.report(Diagnostic::error(None, error.to_string()));
            }
            let mut host = PanelHost {
                document: session,
                presentation: &presentation,
            };
            if let Err(error) = mounted.panel.present(&mut host) {
                session.report(Diagnostic::error(None, error.to_string()));
            }
        }
        self.stale_chrome = false;
        self.show_chrome(&presentation);
        let _ = gui.request_repaint();
        Ok(())
    }

    fn show_chrome(&self, presentation: &UiPresentation) {
        let (Some(session), Some(mounted)) = (&self.session, &self.mounted) else {
            return;
        };
        let title = format!("{} - {}", session.path(), mounted.registration.title);
        let status = if session.has_conflict() {
            "Conflict"
        } else if session.is_dirty() {
            "Unsaved changes"
        } else {
            "Saved"
        };
        let diagnostics = session
            .diagnostics()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        for (id, text) in [(TITLE, title.as_str()), (STATUS, status), (DIAGNOSTICS, &diagnostics)] {
            if let Ok(Some(element)) = presentation.find_element(id) {
                let _ = presentation.set_text(element, text);
            }
        }
    }

    fn chrome<T: EditorWindow>(&mut self, gui: &EditorGui<T>, id: &str) -> Result<(), DocumentError> {
        if let Err(error) = self.run_chrome(gui, id)
            && let Some(session) = &mut self.session
        {
            session.report(Diagnostic::error(None, error.to_string()));
        }
        self.present(gui)
    }

    fn run_chrome<T: EditorWindow>(&mut self, gui: &EditorGui<T>, id: &str) -> Result<(), DocumentError> {
        if id == CLOSE {
            return self.close(gui);
        }
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        match id {
            SAVE => {
                let label = format!("Save {}", session.path());
                session.save(&label)?;
            }
            RELOAD => {
                session.reload()?;
                self.pending = true;
            }
            UNDO => {
                session.undo()?;
                self.pending = true;
            }
            REDO => {
                session.redo()?;
                self.pending = true;
            }
            _ => {}
        }
        Ok(())
    }

    /// Mount the panel at `index` of the picker, which lists `panels_for` in
    /// order. The picker itself reports a choice only when it changes.
    fn choose_panel<T: EditorWindow>(&mut self, gui: &EditorGui<T>, index: i64) -> Result<(), DocumentError> {
        let (Some(session), Some(mounted)) = (&self.session, &self.mounted) else {
            return Ok(());
        };
        let panels = panels_for(session.data_type());
        let chosen = usize::try_from(index)
            .ok()
            .and_then(|index| panels.get(index).copied())
            .filter(|chosen| chosen.id != mounted.registration.id);
        let Some(chosen) = chosen else {
            return Ok(());
        };
        if let Err(error) = self.mount(gui, chosen) {
            if let Some(session) = &mut self.session {
                session.report(Diagnostic::error(None, error.to_string()));
            }
            // The panel still up stays the one the picker marks.
            self.pending = true;
            self.present(gui)?;
        }
        Ok(())
    }

    fn close<T: EditorWindow>(&mut self, gui: &EditorGui<T>) -> Result<(), DocumentError> {
        if !self.can_replace_session() {
            return Ok(());
        }
        let Some(home) = self.home else {
            return Ok(());
        };
        self.session = None;
        self.mounted = None;
        self.pending = false;
        gui.load(home).map_err(DocumentError::Editor)?;
        gui.request_repaint().map_err(DocumentError::Editor)
    }

    fn panel_action<T: EditorWindow>(
        &mut self,
        gui: &EditorGui<T>,
        action: UiActionEvent<'_>,
    ) -> Result<(), DocumentError> {
        // A document mounts between callbacks, and its controls can answer before
        // the next update: presenting after an action would take back what it set.
        if self.pending {
            self.present(gui)?;
        }
        let Some(presentation) = self.presentation(gui)? else {
            return Ok(());
        };
        let (Some(session), Some(mounted)) = (&mut self.session, &mut self.mounted) else {
            return Ok(());
        };
        let handled = action
            .authored_id()
            .is_ok_and(|id| mounted.registration.actions.contains(&id));
        if !handled {
            return Ok(());
        }
        let mut host = PanelHost {
            document: session,
            presentation: &presentation,
        };
        if let Err(error) = mounted.panel.action(&mut host, action) {
            session.report(Diagnostic::error(None, error.to_string()));
        }
        self.show_chrome(&presentation);
        let _ = gui.request_repaint();
        Ok(())
    }
}

/// List the document's panels in the picker, each keyed by its place in
/// `panels_for`, and mark the one mounted.
fn list_panels(presentation: &UiPresentation, data_type: &str, mounted: &Mounted) -> Result<(), DocumentError> {
    let panels = panels_for(data_type);
    let records: Vec<_> = panels
        .iter()
        .enumerate()
        .map(|(index, panel)| UiCollectionRecord::new(index as i64, vec![UiCollectionField::new("title", panel.title)]))
        .collect();
    presentation
        .replace_collection(PANELS, &records)
        .map_err(DocumentError::Editor)?;
    let current = panels
        .iter()
        .position(|panel| panel.id == mounted.registration.id)
        .unwrap_or(0);
    presentation
        .set_binding(CURRENT_PANEL, current as i64)
        .map_err(DocumentError::Editor)?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/document/deck.rs"]
mod tests;
