#![forbid(unsafe_code)]

pub mod editor;
pub mod error;

pub use acacia_editor::project::EnvOverrides;
pub use acacia_editor_host::managed_editor::enable_modifiable_assemblies;
pub use editor::{EditorAction, cmd_editor};
pub use error::EditorCliError;
