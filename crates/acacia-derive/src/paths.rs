//! The path a `ZoneOverride` expansion reaches `acacia-zone` through.

use proc_macro2::TokenStream;
use quote::ToTokens;

/// `acacia_zone::__private` as the crate being expanded names it:
/// `<facade>::__private::zone` in a crate that depends on the `acacia` facade
/// (a game), `acacia_zone::__private` itself in any other.
pub(crate) struct Zone;

pub(crate) const ZONE: Zone = Zone;

impl ToTokens for Zone {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(acacia_macro_paths::private_root("zone", "acacia_zone"));
    }
}

#[cfg(test)]
#[path = "tests/paths/mod.rs"]
mod tests;
