//! The paths every expansion reaches `acacia-net` and the script API through.

use std::path::Path;

use proc_macro2::TokenStream;
use quote::{ToTokens, quote};

/// `acacia_net::__private` as the crate being expanded names it:
/// `acacia::__private::net` in a crate that depends on the `acacia` facade
/// (a game), `acacia_net::__private` itself in any other.
pub(crate) struct Net;

pub(crate) const NET: Net = Net;

/// `acacia_script_rs::__private` as the crate being expanded names it:
/// `acacia::__private::script` in a crate that depends on the `acacia`
/// facade, `acacia_script_rs::__private` in any other.
pub(crate) struct ScriptApi;

pub(crate) const SCRIPT_API: ScriptApi = ScriptApi;

impl ToTokens for Net {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(net_root(expanding_through_facade()));
    }
}

impl ToTokens for ScriptApi {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(script_api_root(expanding_through_facade()));
    }
}

fn net_root(facade: bool) -> TokenStream {
    if facade {
        quote!(::acacia::__private::net)
    } else {
        quote!(::acacia_net::__private)
    }
}

fn script_api_root(facade: bool) -> TokenStream {
    if facade {
        quote!(::acacia::__private::script)
    } else {
        quote!(::acacia_script_rs::__private)
    }
}

fn expanding_through_facade() -> bool {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .and_then(|dir| std::fs::read_to_string(Path::new(&dir).join("Cargo.toml")).ok())
        .is_some_and(|manifest| names_facade(&manifest))
}

/// Whether a `Cargo.toml` is the `acacia` facade or names it in a
/// `[dependencies]` table, its own or a `[target.*]` one. Read line by line:
/// a key `acacia` (or `acacia.workspace`) under such a header, or a
/// `[dependencies.acacia]` header. Dev and build dependencies do not count,
/// since the crate's own code cannot name them.
fn names_facade(manifest: &str) -> bool {
    let mut table = "";
    for line in manifest.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if let Some(header) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            table = header.trim();
            if is_dependency_table(table.strip_suffix(".acacia").unwrap_or_default()) {
                return true;
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if table == "package" && key == "name" && value.trim() == "\"acacia\"" {
            return true;
        }
        if is_dependency_table(table) && matches!(key, "acacia" | "acacia.workspace") {
            return true;
        }
    }
    false
}

fn is_dependency_table(table: &str) -> bool {
    table == "dependencies" || (table.starts_with("target.") && table.ends_with(".dependencies"))
}

#[cfg(test)]
#[path = "tests/paths.rs"]
mod tests;
