use acacia_editor::presentation::preview::provider::AssetPreviewOutcome;

use super::EditorServices;

impl EditorServices {
    /// Whether something the services hold still needs a tick that nothing
    /// wakes the session for.
    pub(crate) fn has_pending_work(&self) -> bool {
        // A visible extension window is updated at an interval only its own
        // code knows.
        let windows = self.extension_windows_shown();
        // A provider preview that has not answered is asked again each tick.
        let preview = self
            .asset_previews
            .borrow()
            .status()
            .is_some_and(|status| status.outcome == AssetPreviewOutcome::Pending);
        // A reload of the editor code held back by a build or a run goes
        // ahead at the first tick after it.
        let reload = self.pending_extension_reload.borrow().is_some();
        // C# editor code queues work for its next tick without telling the
        // host.
        windows || preview || reload || self.uses_managed_extensions()
    }
}
