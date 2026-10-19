use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use acacia_editor::panels::VIEWPORT;

use super::EditorServices;
use crate::managed_editor;

/// The managed overlay instances each open viewport holds, and which overlays
/// the user chose to show or hide.
#[derive(Default)]
pub(super) struct ViewportOverlays {
    /// The viewports the managed session was asked to create overlays for,
    /// with how that went. Reset when a new session installs.
    opened: BTreeMap<String, Result<(), String>>,
    /// Display choices that override an overlay's `DefaultDisplay`. They
    /// survive a code reload.
    displayed: BTreeMap<String, bool>,
}

impl ViewportOverlays {
    pub(super) fn reset_session(&mut self) {
        self.opened.clear();
    }
}

/// One overlay as a viewport presents it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresentedOverlay {
    pub id: String,
    pub title: String,
    /// Whether the user, or the overlay's `DefaultDisplay`, has it displayed.
    pub displayed: bool,
    /// What the overlay's `Visible` reads now.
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
        let declared = self.extension_invocations.borrow().uses_coreclr()
            && !self.managed_editor.borrow().overlays.is_empty();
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
            if previous.is_some_and(|result| result.is_ok()) {
                let _scope = self.extension_scope();
                if let Err(error) = managed_editor::close_viewport(&id) {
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
                managed_editor::open_viewport(&id).map_err(|error| error.to_string())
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
    }

    /// The overlays viewport `viewport` holds, in declaration order.
    pub fn viewport_overlays(
        self: &Rc<Self>,
        viewport: &str,
    ) -> Result<Vec<PresentedOverlay>, String> {
        if !self
            .viewport_overlays
            .borrow()
            .opened
            .contains_key(viewport)
        {
            return Ok(Vec::new());
        }
        let live = {
            let _scope = self.extension_scope();
            managed_editor::viewport_overlays().map_err(|error| error.to_string())?
        };
        let declarations = self.managed_editor.borrow();
        let overlays = self.viewport_overlays.borrow();
        Ok(declarations
            .overlays
            .iter()
            .filter_map(|declared| {
                let state = live
                    .iter()
                    .find(|state| state.viewport == viewport && state.id == declared.id)?;
                Some(PresentedOverlay {
                    id: declared.id.clone(),
                    title: declared.title.clone(),
                    displayed: overlays
                        .displayed
                        .get(&declared.id)
                        .copied()
                        .unwrap_or(declared.default_display),
                    visible: state.visible,
                })
            })
            .collect())
    }

    /// Show or hide overlay `id` in every viewport.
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
        self.viewport_overlays
            .borrow_mut()
            .displayed
            .insert(id.to_string(), displayed);
        Ok(())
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
