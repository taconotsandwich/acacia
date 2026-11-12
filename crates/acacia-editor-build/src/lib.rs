//! Build-script support for engine package editor crates.
//!
//! A package's editor embeds its UI documents: its build script compiles them
//! with [`compile_package_editor_assets`], and the crate embeds each one with
//! `acacia_editor_rs::package_asset!("<path>")`. Its windows then load it as
//! `package://<package>/<path>`, in every editor that links the crate.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The folder under `OUT_DIR` that `acacia_editor_rs::package_asset!` embeds
/// from.
const ASSETS: &str = "package-editor-assets";

/// Compile the UI documents under `dir`, relative to the calling crate, as the
/// documents of the engine package `package`, where
/// `acacia_editor_rs::package_asset!` embeds them from. Call it from the build
/// script of the package's editor crate.
pub fn compile_package_editor_assets(package: &str, dir: &str) {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    let root =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set"))
            .join(dir);
    println!("cargo:rerun-if-changed={}", root.display());
    compile_documents(package, &root, &out.join(ASSETS)).unwrap_or_else(|error| {
        panic!("package editor assets of {package} do not compile: {error}")
    });
    println!("cargo:rustc-env=ACACIA_EDITOR_PACKAGE={package}");
}

/// Compile every `.html` document under `root`, each stylesheet it links
/// inlined, into the same path under `out`, and return their paths.
pub fn compile_documents(package: &str, root: &Path, out: &Path) -> Result<Vec<String>, String> {
    if package.is_empty()
        || !package
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(format!("'{package}' is not an engine package id"));
    }
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .map_err(|error| format!("the engine authoring manifest: {error}"))?;
    let mut documents = Vec::new();
    collect_documents(root, "", &mut documents)?;
    documents.sort();
    for path in &documents {
        let uri = format!("package://{package}/{path}");
        let markup = read(&root.join(path))?;
        let markup = inline_stylesheets(root, path, &markup)?;
        let document = acacia_ui_compiler::compile_ui_document(&uri, &markup, &manifest)
            .map_err(|errors| format!("{uri}:\n{errors}"))?;
        let compiled = out.join(path);
        std::fs::create_dir_all(compiled.parent().expect("a compiled document has a folder"))
            .map_err(|error| format!("{}: {error}", compiled.display()))?;
        std::fs::write(&compiled, document.to_bytes())
            .map_err(|error| format!("{}: {error}", compiled.display()))?;
    }
    Ok(documents)
}

/// The `.html` documents under `folder`, by their '/'-separated paths from
/// the asset root.
fn collect_documents(
    folder: &Path,
    prefix: &str,
    documents: &mut Vec<String>,
) -> Result<(), String> {
    let entries =
        std::fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", folder.display()))?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| format!("{} is not UTF-8", entry.path().display()))?;
        let path = format!("{prefix}{name}");
        if entry.path().is_dir() {
            collect_documents(&entry.path(), &format!("{path}/"), documents)?;
        } else if name.ends_with(".html") {
            documents.push(path);
        }
    }
    Ok(())
}

/// `markup` with each `<link rel="stylesheet">` replaced by the stylesheet it
/// names, which must lie under the asset root: an embedded document has no
/// asset store to load a linked one from.
fn inline_stylesheets(root: &Path, document: &str, markup: &str) -> Result<String, String> {
    let folder = Path::new(document).parent().unwrap_or(Path::new(""));
    let source = acacia_ui_compiler::parse_ui_source(markup);
    let mut inlined = markup.to_owned();
    for href in source.stylesheet_links() {
        if href.contains("://")
            || href.starts_with('/')
            || href.contains('\\')
            || href.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(format!(
                "{document}: stylesheet '{href}' must be a path inside the package's editor assets"
            ));
        }
        let stylesheet = read(&root.join(folder).join(href))?;
        let tag = link_tag(&inlined, href)
            .ok_or_else(|| format!("{document}: cannot find the <link> to '{href}'"))?
            .to_owned();
        inlined = inlined.replacen(&tag, &format!("<style>{stylesheet}</style>"), 1);
    }
    Ok(inlined)
}

/// The text of the `<link>` tag in `markup` whose `href` is `href`.
fn link_tag<'a>(markup: &'a str, href: &str) -> Option<&'a str> {
    let attributes = [format!("href=\"{href}\""), format!("href='{href}'")];
    markup.match_indices("<link").find_map(|(start, _)| {
        let end = start + markup[start..].find('>')? + 1;
        let tag = &markup[start..end];
        attributes
            .iter()
            .any(|attribute| tag.contains(attribute.as_str()))
            .then_some(tag)
    })
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
