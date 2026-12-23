//! The paths every expansion reaches the support modules of the script API,
//! the editor API and the plugin ABI through.

use proc_macro2::TokenStream;
use quote::ToTokens;

/// `acacia_script_rs::__private` as the crate being expanded names it. A
/// crate that depends on the `acacia` facade (a game) reaches it as
/// `<facade>::__private::script`; any other crate (the engine's own, its tests
/// and tools) names `acacia-script-rs` itself.
pub(crate) struct ScriptApi;

pub(crate) const SCRIPT_API: ScriptApi = ScriptApi;

impl ToTokens for ScriptApi {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(acacia_macro_paths::private_root("script", "acacia_script_rs"));
    }
}

/// `acacia_editor_rs::__private` as the crate being expanded names it. A
/// crate that depends on the `acacia` facade (an editor plugin) reaches it as
/// `<facade>::__private::editor`; any other crate names `acacia-editor-rs` itself.
pub(crate) struct EditorApi;

pub(crate) const EDITOR_API: EditorApi = EditorApi;

impl ToTokens for EditorApi {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(acacia_macro_paths::private_root("editor", "acacia_editor_rs"));
    }
}

/// `acacia_dylib::__private` as the crate being expanded names it. A crate
/// that depends on the `acacia` facade (an importer plugin) reaches it as
/// `<facade>::__private::plugin`; any other crate names `acacia-dylib` itself.
pub(crate) struct PluginApi;

pub(crate) const PLUGIN_API: PluginApi = PluginApi;

impl ToTokens for PluginApi {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(acacia_macro_paths::private_root("plugin", "acacia_dylib"));
    }
}

#[cfg(test)]
#[path = "tests/paths.rs"]
mod tests;
