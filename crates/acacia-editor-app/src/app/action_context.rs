use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_editor_host::project_window::ProjectWindowCoordinator;

use crate::managed_editor::ManagedEditorDeclarations;
use acacia_editor::dock::controller::DockState;

use super::ui_resources::UiResources;
use super::RenderCoordinator;
use acacia_editor_host::background_work::BackgroundWorkCoordinator;
use acacia_editor_host::play_presentation::PlayPresentation;
use acacia_editor_host::viewport_input::ViewportInput;

#[derive(Clone)]
pub(super) struct ActionContext(Rc<ActionState>);

pub(super) struct ActionState {
    pub(super) services: Rc<acacia_editor_host::editor_services::EditorServices>,
    pub(super) ui: UiResources,
}

impl ActionContext {
    pub(super) fn compose(state: ActionState) -> Self {
        Self(Rc::new(state))
    }

    pub(super) fn documents(
        &self,
    ) -> &RefCell<acacia_editor_host::document_workflow::DocumentWorkflow> {
        self.0.services.documents()
    }

    pub(super) fn session(&self) -> &Rc<RefCell<EditorSession>> {
        self.0.services.session()
    }

    pub(super) fn project_root(&self) -> Option<PathBuf> {
        self.0.services.project_root()
    }

    pub(super) fn project_windows(&self) -> &Rc<ProjectWindowCoordinator> {
        self.0.services.project_windows()
    }

    pub(super) fn play_presentation(&self) -> &PlayPresentation {
        self.0.services.play_presentation()
    }

    pub(super) fn render(&self) -> &RenderCoordinator {
        self.0.services.render()
    }

    pub(super) fn background(&self) -> &BackgroundWorkCoordinator {
        self.0.services.background()
    }

    pub(super) fn dock(&self) -> &Rc<RefCell<DockState>> {
        self.0.services.dock()
    }

    pub(super) fn managed_editor(&self) -> &Rc<RefCell<ManagedEditorDeclarations>> {
        self.0.services.managed_editor()
    }

    pub(super) fn services(&self) -> &Rc<acacia_editor_host::editor_services::EditorServices> {
        &self.0.services
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    pub(super) fn graph_surface(&self) -> &acacia_editor_host::graph_surface::GraphSurfaceState {
        self.0.services.graph_surface()
    }

    pub(super) fn ui(&self) -> &UiResources {
        &self.0.ui
    }

    /// Transient viewport pointer/key state, shared by the world viewport and
    /// the game view so every window's input callbacks drive one camera.
    pub(super) fn viewport_input(&self) -> &Rc<RefCell<ViewportInput>> {
        self.0.services.viewport_input()
    }
}
