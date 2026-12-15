//! The panels package editor crates add to the shell. A crate registers a
//! [`ShellPanelProvider`] in [`SHELL_PANELS`]; the shell makes one panel from
//! each and calls them in package order, so link order never shows. Each hook
//! runs where the shell's own panels run the same step, and a panel answers
//! only for its own elements, popups and actions.

use acacia_editor::{dock::controller::DockWindow, state::EditorPanelSnapshot};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiActionId, UiDocumentInstanceId, UiElementId};
use acacia_ui_script::{UICollectionRows, UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{WindowInputFrames, WindowMenu, Windows};

use crate::{
    actions::ShellActionError, elements::Elements, reference_field::ReferenceField, thumbnails::ThumbnailTarget,
};

/// A package's panel in the shell. Every hook but the first two does nothing
/// unless the panel takes that step.
pub trait ShellPanel: Send + Sync {
    fn clone_panel(&self) -> Box<dyn ShellPanel>;

    /// The dock panel it shows in. Whether a dock leaf has it selected is the
    /// `visible` its observe hears, and only a shown panel refreshes.
    fn dock_panel(&self) -> &'static str;

    /// The elements it found in this snapshot, which the document grants it.
    fn poll(&mut self, _snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        Vec::new()
    }

    /// Follows this frame's layout and input. `Some` when something changed,
    /// with what failed to report.
    fn observe(
        &mut self,
        _snapshot: &UiPresentationSnapshot,
        _frames: &WindowInputFrames,
        _elements: &Elements,
        _visible: bool,
        _session: &SessionHandle,
        _now: f64,
    ) -> Option<Result<(), ShellActionError>> {
        None
    }

    /// Sees each action before a modal takes it; true when that changed it.
    fn observe_event(&mut self, _event: &UiActionEvent) -> bool {
        false
    }

    /// Ends its gesture, as a modal, a new document or the shell going away
    /// does; true when there was one.
    fn cancel(&mut self, _session: &SessionHandle) -> Result<bool, ShellActionError> {
        Ok(false)
    }

    /// The reference field `event` opens, and the element its popup anchors to.
    fn reference_field(
        &self,
        _event: &UiActionEvent,
        _session: &SessionHandle,
    ) -> Option<(ReferenceField, UiElementId)> {
        None
    }

    /// Takes `event` ahead of the shell's asset, menu and command handling.
    fn handle_early(
        &mut self,
        _event: &UiActionEvent,
        _owner: Option<&DockWindow>,
        _snapshot: &UiPresentationSnapshot,
        _elements: &Elements,
        _session: &SessionHandle,
        _now: f64,
    ) -> Option<Result<(), ShellActionError>> {
        None
    }

    /// Takes `event` ahead of the asset preview, whose surface is `bounds`.
    fn handle_preview(
        &mut self,
        _event: &UiActionEvent,
        _bounds: [f32; 4],
        _session: &SessionHandle,
    ) -> Option<Result<(), ShellActionError>> {
        None
    }

    /// Variant of [`ShellPanel::handle_preview`] with access to shared editor
    /// surfaces (such as the embedded visual UI designer bridge).
    fn handle_preview_with_surfaces(
        &mut self,
        event: &UiActionEvent,
        bounds: [f32; 4],
        _surfaces: &mut crate::surfaces::EditorSurfaces,
        session: &SessionHandle,
    ) -> Option<Result<(), ShellActionError>> {
        self.handle_preview(event, bounds, session)
    }

    /// Updates shared editor surfaces (such as the visual UI designer bridge)
    /// ahead of publishing presentation commands.
    #[allow(clippy::too_many_arguments)]
    fn sync_preview_surfaces(
        &mut self,
        _canvas: acacia_core::Entity,
        _visible: bool,
        _bounds: [f32; 4],
        _scale: f32,
        _pan: [f32; 2],
        _snapshot: &EditorPanelSnapshot,
        _surfaces: &mut crate::surfaces::EditorSurfaces,
    ) {
    }

    /// Writes preview-specific overlay presentation commands from `bridge`.
    #[allow(clippy::too_many_arguments)]
    fn publish_preview(
        &mut self,
        _commands: &mut UiPresentationCommands,
        _document: UiDocumentInstanceId,
        _visible: bool,
        _bounds: [f32; 4],
        _scale: f32,
        _pan: [f32; 2],
        _snapshot: &EditorPanelSnapshot,
        _elements: &Elements,
        _bridge: &crate::ui_designer::UiDesignerBridge,
    ) {
    }

    /// Takes `event` once the shell's own panels have passed on it.
    fn handle(&mut self, _event: &UiActionEvent, _session: &SessionHandle) -> Option<Result<(), ShellActionError>> {
        None
    }

    /// Takes the focused window's keys no shortcut, scope or menu took.
    fn keyboard(
        &mut self,
        _frames: &WindowInputFrames,
        _windows: Option<&Windows>,
        _snapshot: &UiPresentationSnapshot,
        _session: &SessionHandle,
    ) -> Option<Result<(), ShellActionError>> {
        None
    }

    /// Runs a menu action the shell's own commands do not.
    fn command(&mut self, _action: UiActionId, _session: &SessionHandle) -> Option<Result<(), ShellActionError>> {
        None
    }

    /// When it next needs a frame on its own.
    fn next_expiry(&self, _now: f64, _session: &SessionHandle) -> Option<f64> {
        None
    }

    /// Reads the session again before it is presented or shows a menu.
    fn refresh(&mut self, _session: &SessionHandle) {}

    /// Adds its items to the menu bar.
    fn configure_menu(&self, _menus: &mut [WindowMenu], _session: &SessionHandle) {}

    /// The authored context popups it owns.
    fn context_popups(&self) -> &'static [&'static str] {
        &[]
    }

    /// The menu its context popup `popup` shows.
    fn context_menu(&self, _popup: &str) -> Option<WindowMenu> {
        None
    }

    /// Where the platform shows `popup`, when not at the cursor.
    fn context_menu_position(&self, _popup: &str) -> Option<[f64; 2]> {
        None
    }

    /// Runs `command` from its context popup `popup`.
    fn choose_context(
        &mut self,
        _popup: &str,
        _command: &str,
        _session: &SessionHandle,
    ) -> Option<Result<(), ShellActionError>> {
        None
    }

    /// The platform closed its context popup `popup` with nothing chosen.
    fn cancel_context(&mut self, _popup: &str, _session: &SessionHandle) {}

    /// Writes its presentation.
    fn publish(
        &mut self,
        _commands: &mut UiPresentationCommands,
        _document: UiDocumentInstanceId,
        _generation: u32,
        _snapshot: &EditorPanelSnapshot,
        _elements: &Elements,
        _collections: &mut UICollectionRows,
    ) {
    }

    /// The thumbnails it shows.
    fn thumbnails(
        &self,
        _canvas: acacia_core::Entity,
        _snapshot: &UiPresentationSnapshot,
        _session: &SessionHandle,
        _elements: &Elements,
    ) -> Vec<ThumbnailTarget> {
        Vec::new()
    }

    /// Whether the asset preview shows a skeleton for the selected asset.
    fn preview_shows_skeleton(&self, _snapshot: &EditorPanelSnapshot) -> bool {
        false
    }
}

/// Makes a package's panel.
pub struct ShellPanelProvider {
    /// The package it belongs to, which orders it among the others.
    pub package: &'static str,
    pub create: fn() -> Box<dyn ShellPanel>,
}

#[linkme::distributed_slice]
pub static SHELL_PANELS: [ShellPanelProvider];

/// The New asset items a package adds after the shell's fixed ones.
pub struct AssetCreateItems {
    pub package: &'static str,
    /// Each item's command and label.
    pub items: fn(&EditorPanelSnapshot) -> Vec<(String, String)>,
}

#[linkme::distributed_slice]
pub static ASSET_CREATE_ITEMS: [AssetCreateItems];

/// Every package's New asset items, in package order.
pub(crate) fn asset_create_items(snapshot: &EditorPanelSnapshot) -> Vec<(String, String)> {
    let mut providers: Vec<_> = ASSET_CREATE_ITEMS.iter().collect();
    providers.sort_by_key(|provider| provider.package);
    providers
        .into_iter()
        .flat_map(|provider| (provider.items)(snapshot))
        .collect()
}

/// One panel from each provider, in package order.
pub(crate) struct Panels(Vec<Box<dyn ShellPanel>>);

impl Default for Panels {
    fn default() -> Self {
        let mut providers: Vec<_> = SHELL_PANELS.iter().collect();
        providers.sort_by_key(|provider| provider.package);
        Self(providers.into_iter().map(|provider| (provider.create)()).collect())
    }
}

impl Clone for Panels {
    fn clone(&self) -> Self {
        Self(self.0.iter().map(|panel| panel.clone_panel()).collect())
    }
}

impl Panels {
    pub(crate) fn iter(&self) -> impl Iterator<Item = &dyn ShellPanel> {
        self.0.iter().map(|panel| panel.as_ref())
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Box<dyn ShellPanel>> {
        self.0.iter_mut()
    }
}
