use acacia_editor_protocol::{EditorHostRequest, routes::api};
use acacia_ui_api::UIActionId;

#[derive(Debug)]
pub enum ShellActionError {
    CommandRejected(String),
    RouteRejected(String),
    ServicesUnavailable,
    ViewportServicesUnavailable,
    ContextMenuMessage(String),
    TimelineRestoreMessage(String),
    ActionRefused(String),
    ExtensionService(Box<acacia_editor_host::editor_services::ExtensionServiceError>),
    LauncherService(acacia_editor::recent::LauncherServiceError),
    ViewportViewMode(acacia_editor_host::viewport_input::ViewportViewModeError),
    GameView(acacia_editor::presentation::game_view::GameViewError),
    PanelAction(Box<dyn std::error::Error + Send + Sync>),
}

impl ShellActionError {
    pub fn panel_action(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::PanelAction(Box::new(error))
    }

    pub fn refused(reason: impl Into<String>) -> Self {
        Self::ActionRefused(reason.into())
    }
}

impl std::fmt::Display for ShellActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CommandRejected(message)
            | Self::RouteRejected(message)
            | Self::ContextMenuMessage(message)
            | Self::TimelineRestoreMessage(message)
            | Self::ActionRefused(message) => f.write_str(message),
            Self::ServicesUnavailable => f.write_str("The editor services are unavailable."),
            Self::ViewportServicesUnavailable => f.write_str("Editor viewport services are unavailable"),
            Self::ExtensionService(source) => write!(f, "{source}"),
            Self::LauncherService(source) => write!(f, "{source}"),
            Self::ViewportViewMode(source) => write!(f, "{source}"),
            Self::GameView(source) => write!(f, "{source}"),
            Self::PanelAction(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for ShellActionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ExtensionService(source) => Some(source.as_ref()),
            Self::LauncherService(source) => Some(source),
            Self::ViewportViewMode(source) => Some(source),
            Self::GameView(source) => Some(source),
            Self::PanelAction(source) => Some(source.as_ref()),
            Self::CommandRejected(_)
            | Self::RouteRejected(_)
            | Self::ServicesUnavailable
            | Self::ViewportServicesUnavailable
            | Self::ContextMenuMessage(_)
            | Self::TimelineRestoreMessage(_)
            | Self::ActionRefused(_) => None,
        }
    }
}

/// A command's outcome as a toast reports it: only a failure is an error. A
/// command that changed nothing did not fail, as the host routes answer it,
/// and a press on a timeline clip that moved nothing says so with no words.
pub fn result(result: acacia_editor::session::EditorCommandResult) -> Result<(), ShellActionError> {
    use acacia_editor::session::EditorCommandStatus;
    match result.status {
        EditorCommandStatus::Failed => Err(ShellActionError::CommandRejected(result.message)),
        EditorCommandStatus::Succeeded | EditorCommandStatus::NoOp => Ok(()),
    }
}

pub fn request(action: UIActionId) -> Option<EditorHostRequest> {
    [
        ("--save", api::EDITOR_SESSION_APPLICATION_SAVE_CURRENT_WORLD),
        ("--undo", api::EDITOR_SESSION_UNDO_UNDO),
        ("--redo", api::EDITOR_SESSION_UNDO_REDO),
    ]
    .into_iter()
    .find(|(name, _)| action == UIActionId::from_name(name))
    .map(|(_, api)| EditorHostRequest::new(api))
}

pub fn execute(
    action: UIActionId,
    session: &acacia_editor_host::session_thread::SessionHandle,
) -> Option<Result<(), ShellActionError>> {
    if let Some(request) = request(action) {
        // A failed command's words are in its error, not in its message.
        return Some(match session.dispatch(request).error {
            None => Ok(()),
            Some(error) => Err(ShellActionError::RouteRejected(error.message)),
        });
    }
    if action == UIActionId::from_name("--clear-recent") {
        return Some(
            session
                .with_session(|session| {
                    session
                        .clear_recent_projects()
                        .map(|_| ())
                        .map_err(ShellActionError::LauncherService)
                })
                .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
        );
    }
    if action == UIActionId::from_name("--project-settings") {
        return Some(
            session
                .command(|session| session.select_project_settings())
                .map(result)
                .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
        );
    }
    let duplicate = action == UIActionId::from_name("--duplicate");
    if !duplicate && action != UIActionId::from_name("--delete") {
        return None;
    }
    Some(
        session
            .command(move |session| {
                if duplicate {
                    session.duplicate_node_selection()
                } else {
                    session.delete_node_selection()
                }
            })
            .map(result)
            .unwrap_or(Err(ShellActionError::ServicesUnavailable)),
    )
}
