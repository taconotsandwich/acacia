use std::path::{Path, PathBuf};

use acacia_project::native_plugins::play_image::{ProjectPlayImage, image_root};

use super::ManagedEditorLoadError;
use super::declarations::{ManagedEditorDeclarations, parse_declarations};
use super::producer::DeclarationProducer;

/// Reads the declaration artifact exported by a project's linked Play image.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RustDeclarationProducer {
    artifact: PathBuf,
}

impl RustDeclarationProducer {
    pub fn new(artifact: PathBuf) -> Self {
        Self { artifact }
    }

    /// An unbuilt project or one without Rust scripts has no Rust declarations.
    /// A published image must match the current project and its script crates.
    pub fn for_project(project_root: &Path) -> Result<Option<Self>, ManagedEditorLoadError> {
        let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
            .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?;
        if manifest.native_plugins.is_empty()
            || !image_root(project_root).join("current.json").exists()
        {
            return Ok(None);
        }
        let plugins = acacia_project::native_plugins::resolve_native_plugins(
            project_root,
            &manifest,
            None,
            &|| false,
        )
        .map_err(|error| ManagedEditorLoadError::Project(error.to_string()))?;
        if !plugins.iter().any(|plugin| plugin.links_script_api) {
            return Ok(None);
        }
        let image =
            ProjectPlayImage::load(project_root).map_err(ManagedEditorLoadError::Project)?;
        Ok(Some(Self::new(image.editor_declarations)))
    }
}

impl DeclarationProducer for RustDeclarationProducer {
    fn reload_declarations(
        &self,
        _extra_plugin_assembly: Option<&Path>,
        _window_state: Option<&super::EditorWindowStateLocation>,
        _engine_packages: &[String],
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        _replace_native_plugins: &dyn Fn() -> super::producer::NativeLibraries,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        let json = std::fs::read_to_string(&self.artifact).map_err(|error| {
            ManagedEditorLoadError::Project(format!("read {}: {error}", self.artifact.display()))
        })?;
        let declarations = parse_declarations(&json)?;
        validate(&declarations)?;
        Ok(declarations)
    }
}
