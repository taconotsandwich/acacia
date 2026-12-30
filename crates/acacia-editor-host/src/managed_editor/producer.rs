use std::collections::BTreeMap;
use std::path::Path;

use super::ManagedEditorLoadError;
use super::bootstrap::coreclr_startup_declarations;
use super::declarations::ManagedEditorDeclarations;

/// The library each native plugin running in the editor is imported from, by
/// project key.
pub type NativeLibraries = BTreeMap<String, String>;

/// Source of the editor's startup declarations for one open project.
///
/// [`CoreClrDeclarationProducer`] asks the managed editor for the declarations
/// of the C# editor code. Whatever a producer loads is decoded by the one
/// shared path in [`super::declarations`], so every producer's declarations
/// parse identically.
pub trait DeclarationProducer {
    /// Load (or reload) the startup declarations. `extra_plugin_assembly` is the
    /// open project's compiled script assembly, when it already exists, so a
    /// producer can pick up plugin types the project itself defines.
    /// `window_state` supplies that project's identity, storage location, and
    /// already-read managed window states; `None` keeps metadata-only and
    /// fixture sessions off the filesystem.
    /// `engine_packages` are the open project's enabled engine packages; the
    /// declarations other engine packages own are left out.
    /// A producer that runs code calls `before_stop` after candidate
    /// validation passes and before stopping old code (marking the point of
    /// no return), then calls `after_stop` once its old code has stopped and
    /// before its new code starts, returning the libraries the new code can
    /// import.
    fn reload_declarations(
        &self,
        extra_plugin_assembly: Option<&Path>,
        window_state: Option<&super::ManagedWindowStateInput>,
        engine_packages: &[String],
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        before_stop: &dyn Fn(),
        after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError>;

    /// A load with no native plugins to replace.
    fn startup_declarations(
        &self,
        extra_plugin_assembly: Option<&Path>,
        window_state: Option<&super::ManagedWindowStateInput>,
        engine_packages: &[String],
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        self.reload_declarations(
            extra_plugin_assembly,
            window_state,
            engine_packages,
            validate,
            &|| {},
            &|| Ok(NativeLibraries::new()),
        )
    }
}

/// The producer that asks the managed editor, over CoreCLR, for its declarations.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CoreClrDeclarationProducer;

impl DeclarationProducer for CoreClrDeclarationProducer {
    fn reload_declarations(
        &self,
        extra_plugin_assembly: Option<&Path>,
        window_state: Option<&super::ManagedWindowStateInput>,
        engine_packages: &[String],
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        before_stop: &dyn Fn(),
        after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        coreclr_startup_declarations(
            extra_plugin_assembly,
            window_state,
            engine_packages,
            validate,
            before_stop,
            after_stop,
        )
    }
}

/// The producer the host uses when it is not told otherwise: CoreCLR.
pub fn default_declaration_producer() -> &'static dyn DeclarationProducer {
    &CoreClrDeclarationProducer
}
