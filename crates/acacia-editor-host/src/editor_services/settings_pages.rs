use std::rc::Rc;

use acacia_editor::panels::INSPECTOR;

use super::EditorServices;
use crate::managed_editor::SettingsPageState;

/// The settings page the managed session was asked to show, and what it
/// read when last evaluated.
#[derive(Default)]
pub(super) struct SettingsPages {
    /// The page the managed session was asked to show, with how that went.
    /// Reset when a new session installs.
    shown: Option<(String, Result<(), String>)>,
    live: Option<SettingsPageState>,
}

impl SettingsPages {
    pub(super) fn reset_session(&mut self) {
        *self = Self::default();
    }
}

/// The settings page Project Settings shows, as the Inspector presents it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresentedSettingsPage {
    pub path: String,
    /// This showing of the page; a new one each time it is shown.
    pub instance: u64,
    /// The project-relative document its `CreateGUI` loaded.
    pub document: Option<String>,
    /// How many repaints its GUI asked for; a change republishes it.
    pub repaints: u64,
}

impl EditorServices {
    /// The declared page the Inspector shows, while the managed session runs
    /// and the Inspector panel is mounted.
    fn wanted_settings_page(&self) -> Option<String> {
        if !self.extensions_active.get() || !self.dock.borrow().is_panel_mounted(INSPECTOR) {
            return None;
        }
        let path = self.session.borrow().shown_settings_page()?.to_owned();
        self.managed_editor
            .borrow()
            .settings_pages
            .iter()
            .any(|page| page.path == path)
            .then_some(path)
    }

    /// Have the managed session show the page the Inspector shows: the page
    /// shown before is deactivated, and the new one builds its GUI. Call with
    /// no session borrow held.
    pub fn sync_settings_page(self: &Rc<Self>) {
        let wanted = self.wanted_settings_page();
        let shown = self
            .settings_pages
            .borrow()
            .shown
            .as_ref()
            .map(|(path, _)| path.clone());
        if wanted == shown {
            return;
        }
        let result = {
            let _scope = self.extension_scope();
            self.provider_show_settings(shown.as_deref(), wanted.as_deref())
        };
        if let Err(error) = &result {
            self.report_settings_page_error(format!(
                "Settings page '{}' could not be shown: {error}",
                wanted.as_deref().unwrap_or_default()
            ));
        }
        self.settings_pages.borrow_mut().shown = wanted.map(|path| (path, result));
        self.refresh_settings_page();
    }

    /// Read what the shown page presents now. A failed read keeps the last
    /// state.
    pub(crate) fn refresh_settings_page(self: &Rc<Self>) {
        let path = self
            .settings_pages
            .borrow()
            .shown
            .as_ref()
            .map(|(path, _)| path.clone());
        let Some(path) = path else {
            self.settings_pages.borrow_mut().live = None;
            return;
        };
        let read = {
            let _scope = self.extension_scope();
            self.provider_settings_snapshot(&path)
        };
        match read {
            Ok(live) => self.settings_pages.borrow_mut().live = live,
            Err(error) => {
                self.report_settings_page_error(format!("The shown settings page could not be read: {error}"))
            }
        }
    }

    /// The settings page Project Settings shows, as it read when last
    /// evaluated.
    pub fn settings_page(&self) -> Option<PresentedSettingsPage> {
        let pages = self.settings_pages.borrow();
        let (path, _) = pages.shown.as_ref()?;
        let live = pages.live.as_ref().filter(|live| live.path == *path)?;
        Some(PresentedSettingsPage {
            path: live.path.clone(),
            instance: live.instance,
            document: live.document.clone(),
            repaints: live.repaints,
        })
    }

    fn report_settings_page_error(&self, error: String) {
        self.session
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                error,
                "editor settings pages",
            ));
    }
}

#[cfg(test)]
#[path = "../tests/editor_services/settings_pages.rs"]
mod tests;
