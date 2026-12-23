//! The path an engine macro's expansion takes to the engine crate it names.
//!
//! A crate whose `Cargo.toml` names the `acacia` facade (a game or a plugin)
//! names no other engine crate, so its expansions reach an engine crate's
//! `__private` module through `::<facade>::__private::<module>`, under the
//! name the crate gives the facade. Any other crate (the engine's own, their
//! tests and tools) names the engine crate itself.

#![forbid(unsafe_code)]

use std::path::Path;

use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;

const FACADE: &str = "acacia";

/// The `__private` module of `engine_crate` as the crate being expanded
/// names it: `::<facade>::__private::<facade_module>` when its `Cargo.toml`
/// names the facade, `::<engine_crate>::__private` otherwise.
pub fn private_root(facade_module: &str, engine_crate: &str) -> TokenStream {
    private_root_for(expanded_crate_facade().as_deref(), facade_module, engine_crate)
}

/// [`private_root`] for a crate that names the facade `facade`, or names no
/// facade (`None`).
pub fn private_root_for(facade: Option<&str>, facade_module: &str, engine_crate: &str) -> TokenStream {
    match facade {
        Some(facade) => {
            let facade = Ident::new(facade, Span::call_site());
            let module = Ident::new(facade_module, Span::call_site());
            quote!(::#facade::__private::#module)
        }
        None => {
            let engine_crate = Ident::new(engine_crate, Span::call_site());
            quote!(::#engine_crate::__private)
        }
    }
}

/// The name the crate being expanded gives the facade, read from the
/// `Cargo.toml` in `CARGO_MANIFEST_DIR`.
pub fn expanded_crate_facade() -> Option<String> {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR")?;
    let manifest = std::fs::read_to_string(Path::new(&dir).join("Cargo.toml")).ok()?;
    facade_name(&manifest)
}

/// The crate name a `Cargo.toml` gives the facade: `acacia` when it is the
/// facade itself, otherwise the key of the facade's entry in a
/// `[dependencies]` table, its own or a `[target.*]` one, with `-` read as
/// `_` as Cargo names the crate. The entry is the key `acacia` or any key
/// whose `package` is `acacia`. Dev and build dependencies do not count,
/// since the crate's own code cannot name them. `None` when the manifest
/// names no facade or does not parse.
pub fn facade_name(manifest: &str) -> Option<String> {
    let manifest: toml::Table = manifest.parse().ok()?;
    let package = manifest.get("package").and_then(|package| package.get("name"));
    if package.and_then(toml::Value::as_str) == Some(FACADE) {
        return Some(FACADE.to_owned());
    }
    let target_dependencies = manifest
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(toml::Table::values)
        .filter_map(|target| target.get("dependencies"));
    manifest
        .get("dependencies")
        .into_iter()
        .chain(target_dependencies)
        .filter_map(toml::Value::as_table)
        .find_map(facade_key)
}

fn facade_key(dependencies: &toml::Table) -> Option<String> {
    dependencies.iter().find_map(|(key, entry)| {
        let package = entry.get("package").and_then(toml::Value::as_str).unwrap_or(key);
        (package == FACADE).then(|| key.replace('-', "_"))
    })
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
