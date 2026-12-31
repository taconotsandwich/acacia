use std::collections::BTreeMap;
use std::path::Path;

use super::ManagedEditorLoadError;
use super::bootstrap::coreclr_startup_declarations;
use super::declarations::ManagedEditorDeclarations;

/// The library each native plugin running in the editor is imported from, by
/// project key.
pub type NativeLibraries = BTreeMap<String, String>;

/// Inputs for loading managed editor declarations for a project.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeclarationLoadRequest<'a> {
    pub project_root: Option<&'a Path>,
    pub extra_plugin_assembly: Option<&'a Path>,
    pub window_state: Option<&'a super::ManagedWindowStateInput>,
    pub engine_packages: &'a [String],
}

/// Source of the editor's startup declarations for one open project.
///
/// [`CoreClrDeclarationProducer`] asks the managed editor for the declarations
/// of the C# editor code. Whatever a producer loads is decoded by the one
/// shared path in [`super::declarations`], so every producer's declarations
/// parse identically.
pub trait DeclarationProducer {
    /// Load (or reload) the startup declarations for `request`.
    /// A producer that runs code calls `before_stop` after candidate
    /// validation passes and before stopping its own old code (marking the
    /// point of no return and stopping any providers that precede it in
    /// [`super::ExtensionProvider::CODE_STOP_ORDER`]), then calls `after_stop`
    /// once its old code has stopped and before its new code starts, returning
    /// the libraries the new code can import.
    fn reload_declarations(
        &self,
        request: DeclarationLoadRequest<'_>,
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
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
            DeclarationLoadRequest {
                project_root: None,
                extra_plugin_assembly,
                window_state,
                engine_packages,
            },
            validate,
            &|| Ok(()),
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
        request: DeclarationLoadRequest<'_>,
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
        after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        coreclr_startup_declarations(request, validate, before_stop, after_stop)
    }
}

/// The producer the host uses when it is not told otherwise: CoreCLR.
pub fn default_declaration_producer() -> &'static dyn DeclarationProducer {
    &CoreClrDeclarationProducer
}
