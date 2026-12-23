//! The paths every expansion reaches `acacia-net` and the script API through.

use proc_macro2::TokenStream;
use quote::ToTokens;

/// `acacia_net::__private` as the crate being expanded names it:
/// `<facade>::__private::net` in a crate that depends on the `acacia` facade
/// (a game), `acacia_net::__private` itself in any other.
pub(crate) struct Net;

pub(crate) const NET: Net = Net;

/// `acacia_script_rs::__private` as the crate being expanded names it:
/// `<facade>::__private::script` in a crate that depends on the `acacia`
/// facade, `acacia_script_rs::__private` in any other.
pub(crate) struct ScriptApi;

pub(crate) const SCRIPT_API: ScriptApi = ScriptApi;

impl ToTokens for Net {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(acacia_macro_paths::private_root("net", "acacia_net"));
    }
}

impl ToTokens for ScriptApi {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(acacia_macro_paths::private_root("script", "acacia_script_rs"));
    }
}

#[cfg(test)]
#[path = "tests/paths.rs"]
mod tests;
