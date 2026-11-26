use super::*;

impl EditorShell {
    pub(super) fn poll_package_elements(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        found: &mut Vec<acacia_ui_api::UiElementId>,
    ) {
        for panel in self.panels.iter_mut() {
            found.extend(panel.poll(snapshot));
        }
    }

    pub(super) fn observe_package_panels(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        dock_frame: Option<&dock::DockFrame>,
        session: &SessionHandle,
        now: f64,
    ) -> bool {
        let mut changed = false;
        for panel in self.panels.iter_mut() {
            let visible = shows(dock_frame, panel.dock_panel());
            if let Some(result) =
                panel.observe(snapshot, frames, &self.elements, visible, session, now)
            {
                self.notifications.report(now, result);
                changed = true;
            }
        }
        changed
    }

    /// Ends every package panel's gesture; true when one had a gesture.
    pub(super) fn cancel_panels(&mut self, now: f64, session: &SessionHandle) -> bool {
        let mut changed = false;
        for panel in self.panels.iter_mut() {
            match panel.cancel(session) {
                Ok(cancelled) => changed |= cancelled,
                Err(error) => self.notifications.report(now, Err(error)),
            }
        }
        changed
    }
}

/// Whether a dock leaf has `panel` selected.
pub(super) fn shows(dock_frame: Option<&dock::DockFrame>, panel: &str) -> bool {
    dock_frame.is_some_and(|frame| frame.leaves.iter().any(|leaf| leaf.selected_panel == panel))
}

/// The package panels the shell still holds. A registration in this crate's
/// own linkme slice would be unsafe code, so these join the slice's providers
/// by hand until their package editor crates take them.
pub(crate) static OWN_PANELS: &[&panels::ShellPanelProvider] = &[
    #[cfg(feature = "editor-package-acacia-animation2d")]
    &crate::animation::ANIMATION_PANEL,
    #[cfg(feature = "editor-package-acacia-graph")]
    &crate::graph::GRAPH_PANEL,
    #[cfg(feature = "editor-package-acacia-timeline")]
    &crate::timeline::TIMELINE_PANEL,
];

/// The New asset items the shell still holds, as [`OWN_PANELS`].
pub(crate) static OWN_ASSET_ITEMS: &[&panels::AssetCreateItems] = &[
    #[cfg(feature = "editor-package-acacia-graph")]
    &crate::graph::GRAPH_ASSETS,
];
