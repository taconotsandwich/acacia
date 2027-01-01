//! The paths every expansion reaches the support modules of the script API,
//! the behavior API and the editor API through.

use proc_macro2::TokenStream;
use quote::{ToTokens, quote};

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

/// `acacia_behavior::__private` as the crate being expanded names it:
/// `<facade>::__private::behavior` in a game.
pub(crate) struct BehaviorApi;

pub(crate) const BEHAVIOR_API: BehaviorApi = BehaviorApi;

impl ToTokens for BehaviorApi {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(acacia_macro_paths::private_root("behavior", "acacia_behavior"));
    }
}

/// `acacia_editor_rs::__private`, by that name in every crate: the editor
/// attributes are for the engine's own editor crates, which name
/// `acacia-editor-rs` themselves, and the facade carries no editor API.
pub(crate) struct EditorApi;

pub(crate) const EDITOR_API: EditorApi = EditorApi;

impl ToTokens for EditorApi {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(quote!(::acacia_editor_rs::__private));
    }
}

#[cfg(test)]
#[path = "tests/paths.rs"]
mod tests;
