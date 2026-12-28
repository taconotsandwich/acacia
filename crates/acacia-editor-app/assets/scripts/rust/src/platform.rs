use acacia_core::Resource;

pub enum PlatformRequest {
    ExportTrace,
    SaveWorldAs,
    ImportAsset,
    MoveAsset(acacia_editor_host::file_selection::FileSelection),
    AssetSource {
        relative: String,
        path: std::path::PathBuf,
        reveal: bool,
    },
    OpenProject,
    BrowseProjectLocation,
    CreateProject(acacia_editor_host::new_project::NewProjectDraft),
    OpenRecentProject(std::path::PathBuf),
    ReturnToLauncher,
    Document(acacia_editor_host::document_workflow::DocumentIntent),
    RebuildBeforePlay(acacia_editor_host::play_builds::PlayBuildPrompt),
    WindowClose(acacia_editor_host::managed_editor::WindowClosePrompt),
    /// A web page to open in the browser, such as a component's help page.
    OpenUrl(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameProjectDraft {
    pub open: bool,
    pub name: String,
    pub save_name: String,
    pub error: String,
}

impl RenameProjectDraft {
    pub fn begin(&mut self, name: String, save_name: String) {
        *self = Self {
            open: true,
            name,
            save_name,
            error: String::new(),
        };
    }

    pub fn edit(&mut self, value: &str) {
        if !self.open {
            return;
        }
        self.name = value.into();
        self.error.clear();
    }

    pub fn cancel(&mut self) {
        *self = Self::default();
    }
}

#[derive(Default)]
pub struct EditorPlatform {
    pub requests: Vec<PlatformRequest>,
    pub dialog_open: bool,
    pub new_project: acacia_editor_host::new_project::NewProjectDraft,
    pub rename_project: RenameProjectDraft,
    pub project_window: Option<u64>,
    pub templates: Vec<acacia_editor_host::new_project::NewProjectTemplate>,
    pub notifications: Vec<acacia_editor_host::notifications::EditorNotification>,
    /// Why the shell's last update asked for the frame after it at once, for
    /// a host to name when the editor never goes idle.
    pub follow_ups: Vec<&'static str>,
}

impl Resource for EditorPlatform {}

impl EditorPlatform {
    pub fn modal_open(&self) -> bool {
        self.dialog_open || self.new_project.open || self.rename_project.open
    }
    pub fn command(&mut self, action: acacia_ui_api::UIActionId) -> bool {
        if action == acacia_ui_api::UIActionId::from_name("--import-asset") {
            if !self.dialog_open {
                self.requests.push(PlatformRequest::ImportAsset);
            }
            return true;
        }
        if action == acacia_ui_api::UIActionId::from_name("--open-project") {
            if !self.dialog_open {
                self.requests.push(PlatformRequest::OpenProject);
            }
            return true;
        }
        if action == acacia_ui_api::UIActionId::from_name("--save-as") {
            if !self.dialog_open {
                self.requests.push(PlatformRequest::SaveWorldAs);
            }
            return true;
        }
        if action == acacia_ui_api::UIActionId::from_name("--return-to-launcher") {
            if !self.dialog_open {
                self.requests.push(PlatformRequest::ReturnToLauncher);
            }
            return true;
        }
        use acacia_editor::state::NodeDimension;
        use acacia_editor_host::document_workflow::DocumentIntent;
        let Some((_, intent)) = [
            ("--new-world", DocumentIntent::New(NodeDimension::General)),
            ("--new-world-2d", DocumentIntent::New(NodeDimension::D2)),
            ("--new-world-3d", DocumentIntent::New(NodeDimension::D3)),
            ("--open-world", DocumentIntent::Open),
            ("--close-world", DocumentIntent::Close),
            ("--quit", DocumentIntent::Quit),
        ]
        .into_iter()
        .find(|(name, _)| acacia_ui_api::UIActionId::from_name(name) == action) else {
            return false;
        };
        if !self.dialog_open {
            self.requests.push(PlatformRequest::Document(intent));
        }
        true
    }
}
