//! Script-facing API re-exports.

pub use crate::AssetHandle;
pub use crate::Awake;
pub use crate::EventStream;
pub use crate::FixedUpdate;
pub use crate::InspectorAttribute;
pub use crate::LateUpdate;
pub use crate::NodePath;
pub use crate::OnApplicationFocusGained;
pub use crate::OnApplicationFocusLost;
pub use crate::OnApplicationQuit;
pub use crate::OnDestroy;
pub use crate::OnDisable;
pub use crate::OnEnable;
pub use crate::Options;
pub use crate::PersistenceRegistry;
pub use crate::Profiler;
pub use crate::ProfilerScope;
pub use crate::SaveSystem;
pub use crate::Start;
pub use crate::Update;
#[cfg(feature = "plugin")]
pub use crate::options;
#[cfg(feature = "ui")]
pub use crate::ui::UIListener;
#[cfg(feature = "ui")]
pub use crate::ui::UIPresentation;

#[cfg(feature = "plugin")]
pub mod editor {
    pub use crate::editor::agentic_tool;
    pub use crate::editor::custom_field_drawer;
    pub use crate::editor::draw_gizmo;
    pub use crate::editor::editor_tool;
    pub use crate::editor::editor_window;
    pub use crate::editor::menu_item;
    pub use crate::editor::on_code_deinitializing;
    pub use crate::editor::on_code_initializing;
    pub use crate::editor::on_code_loaded;
    pub use crate::editor::on_code_unloading;
    pub use crate::editor::on_entering_edit_mode;
    pub use crate::editor::on_exiting_edit_mode;
    pub use crate::editor::on_exiting_play_mode;
    pub use crate::editor::overlay;
    pub use crate::editor::settings_page;
    pub use crate::editor::shortcut;
}
