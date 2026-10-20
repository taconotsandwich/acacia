use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::panels::VIEWPORT;

use super::EditorServices;
use crate::managed_editor::ViewportOverlayState;

mod display;

/// The managed overlay instances each open viewport holds, and which overlays
/// the user chose to show or hide.
#[derive(Default)]
pub(super) struct ViewportOverlays {
    /// The viewports the managed session was asked to create overlays for,
    /// with how that went. Reset when a new session installs.
    opened: BTreeMap<String, Result<(), String>>,
    /// What the live overlays read when the editor last evaluated them: when
    /// a viewport opened or closed, the selection or the play state changed,
    /// a command ran, or their panels were presented.
    live: Vec<ViewportOverlayState>,
    /// Display choices that override an overlay's `DefaultDisplay`. They
    /// survive a code reload, and are kept per project in the user's state.
    displayed: BTreeMap<String, bool>,
    /// The project `displayed` belongs to.
    choices_for: Option<PathBuf>,
}

impl ViewportOverlays {
    pub(super) fn reset_session(&mut self) {
        self.opened.clear();
        self.live.clear();
    }
}

/// One overlay as a viewport presents it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresentedOverlay {
    /// The viewport panel that holds the overlay.
    pub viewport: String,
    pub id: String,
    pub title: String,
    /// The managed instance; a new one after a reload.
    pub instance: u64,
    /// The project-relative document its `CreatePanelContent` loaded.
    pub document: Option<String>,
    /// How many repaints the panel content asked for; a change republishes it.
    pub repaints: u64,
    /// Whether the user, or the overlay's `DefaultDisplay`, has it displayed.
    pub displayed: bool,
    /// What the overlay's `Visible` read when last evaluated.
    pub visible: bool,
}

impl PresentedOverlay {
    /// Whether the viewport draws the overlay.
    pub fn shown(&self) -> bool {
        self.displayed && self.visible
    }
}

impl EditorServices {
    /// The viewports whose overlays should be alive: each mounted viewport
    /// panel, while the managed session declares overlays.
    fn wanted_overlay_viewports(&self) -> BTreeSet<String> {
        let declared =
            self.extensions_active.get() && !self.managed_editor.borrow().overlays.is_empty();
        if declared && self.dock.borrow().is_panel_mounted(VIEWPORT) {
            BTreeSet::from([VIEWPORT.to_string()])
        } else {
            BTreeSet::new()
        }
    }

    /// Whether [`Self::sync_viewport_overlays`] would do nothing.
    pub(crate) fn viewport_overlays_settled(&self) -> bool {
        let wanted = self.wanted_overlay_viewports();
        let overlays = self.viewport_overlays.borrow();
        overlays.opened.len() == wanted.len()
            && wanted.iter().all(|id| overlays.opened.contains_key(id))
    }

    /// Create the overlays of each viewport that opened and destroy those of
    /// each viewport that closed.
    pub fn sync_viewport_overlays(self: &Rc<Self>) {
        {
            let _scope = self.extension_scope();
            if let Err(error) = self.register_rust_overlays() {
                self.report_overlay_error(error);
            }
        }
        let wanted = self.wanted_overlay_viewports();
        let closed = self
            .viewport_overlays
            .borrow()
            .opened
            .keys()
            .filter(|id| !wanted.contains(*id))
            .cloned()
            .collect::<Vec<_>>();
        for id in closed {
            let previous = self.viewport_overlays.borrow_mut().opened.remove(&id);
            if previous.is_some() {
                let _scope = self.extension_scope();
                if let Err(error) = self.overlay_operation(&id, false) {
                    self.report_overlay_error(format!(
                        "Overlays of viewport '{id}' failed while destroyed: {error}"
                    ));
                }
            }
        }
        for id in wanted {
            if self.viewport_overlays.borrow().opened.contains_key(&id) {
                continue;
            }
            let result = {
                let _scope = self.extension_scope();
                self.overlay_operation(&id, true)
            };
            if let Err(error) = &result {
                self.report_overlay_error(format!(
                    "Overlays of viewport '{id}' could not be created: {error}"
                ));
            }
            self.viewport_overlays
                .borrow_mut()
                .opened
                .insert(id, result);
        }
        self.refresh_viewport_overlays();
    }

    /// Read what the live overlays show now. A failed read keeps the last
    /// state; the next evaluation reads them again.
    pub(crate) fn refresh_viewport_overlays(self: &Rc<Self>) {
        if self.viewport_overlays.borrow().opened.is_empty() {
            self.viewport_overlays.borrow_mut().live.clear();
            return;
        }
        let read = {
            let _scope = self.extension_scope();
            self.provider_overlay_snapshot()
        };
        match read {
            Ok(live) => self.viewport_overlays.borrow_mut().live = live,
            Err(error) => self.report_overlay_error(format!("Overlays could not be read: {error}")),
        }
    }

    /// The overlays each open viewport holds, in declaration order, as they
    /// read when last evaluated.
    pub fn viewport_overlays(&self) -> Vec<PresentedOverlay> {
        let declarations = self.managed_editor.borrow();
        let overlays = self.viewport_overlays.borrow();
        overlays
            .opened
            .keys()
            .flat_map(|viewport| {
                declarations.overlays.iter().filter_map(|declared| {
                    let state = overlays
                        .live
                        .iter()
                        .find(|state| state.viewport == *viewport && state.id == declared.id)?;
                    Some(PresentedOverlay {
                        viewport: viewport.clone(),
                        id: declared.id.clone(),
                        title: declared.title.clone(),
                        instance: state.instance,
                        document: state.document.clone(),
                        repaints: state.repaints,
                        displayed: overlays
                            .displayed
                            .get(&declared.id)
                            .copied()
                            .unwrap_or(declared.default_display),
                        visible: state.visible,
                    })
                })
            })
            .collect()
    }

    /// Load the display choices kept for the open project, once per project.
    /// Without the user's directories they are kept only in memory.
    pub(super) fn load_overlay_choices(&self) {
        let root = self.project_root();
        if self.viewport_overlays.borrow().choices_for == root {
            return;
        }
        let paths = self.dock.borrow().user_paths().cloned();
        let loaded = match (&root, paths) {
            (Some(root), Some(paths)) => display::load(&paths, root).unwrap_or_else(|error| {
                self.report_overlay_error(format!("Overlay choices were not read: {error}"));
                BTreeMap::new()
            }),
            _ => BTreeMap::new(),
        };
        let mut overlays = self.viewport_overlays.borrow_mut();
        overlays.choices_for = root;
        overlays.displayed = loaded;
    }

    /// Show or hide overlay `id` in every viewport, and keep the choice for
    /// the project. A choice that could not be saved still holds; the error
    /// says why it was not kept.
    pub fn set_overlay_displayed(&self, id: &str, displayed: bool) -> Result<(), String> {
        if !self
            .managed_editor
            .borrow()
            .overlays
            .iter()
            .any(|overlay| overlay.id == id)
        {
            return Err(format!(
                "Editor overlay '{id}' is not registered in this session."
            ));
        }
        let choices = {
            let mut overlays = self.viewport_overlays.borrow_mut();
            overlays.displayed.insert(id.to_string(), displayed);
            overlays.displayed.clone()
        };
        let (Some(root), Some(paths)) = (
            self.viewport_overlays.borrow().choices_for.clone(),
            self.dock.borrow().user_paths().cloned(),
        ) else {
            return Ok(());
        };
        display::save(&paths, &root, &choices)
            .map_err(|error| format!("The overlay choice was not saved: {error}"))
    }

    fn report_overlay_error(&self, error: String) {
        self.session
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                error,
                "editor overlays",
            ));
    }
}
