//! Build-script support for engine package editor crates.
//!
//! A package's editor embeds its UI documents and tool icons: its build
//! script prepares them with [`compile_package_editor_assets`], and the crate
//! embeds each one with `acacia_editor_rs::package_asset!("<path>")`. The
//! editor then loads it as `package://<package>/<path>`, in every editor that
//! links the crate.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The folder under `OUT_DIR` that `acacia_editor_rs::package_asset!` embeds
/// from.
const ASSETS: &str = "package-editor-assets";

/// Prepare the assets under `dir`, relative to the calling crate, as the
/// assets of the engine package `package`, where
/// `acacia_editor_rs::package_asset!` embeds them from. Call it from the build
/// script of the package's editor crate.
pub fn compile_package_editor_assets(package: &str, dir: &str) {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set")).join(dir);
    println!("cargo:rerun-if-changed={}", root.display());
    prepare_assets(package, &root, &out.join(ASSETS))
        .unwrap_or_else(|error| panic!("package editor assets of {package} do not compile: {error}"));
    println!("cargo:rustc-env=ACACIA_EDITOR_PACKAGE={package}");
}

/// Put every asset under `root` at the same path under `out`, and return
/// their paths: each `.html` document compiled, each stylesheet it links
/// inlined, and each `.png` image as it is.
pub fn prepare_assets(package: &str, root: &Path, out: &Path) -> Result<Vec<String>, String> {
    if package.is_empty()
        || !package
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(format!("'{package}' is not an engine package id"));
    }
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .map_err(|error| format!("the engine authoring manifest: {error}"))?;
    let mut assets = Vec::new();
    collect_assets(root, "", &mut assets)?;
    assets.sort();
    for path in &assets {
        let bytes = if path.ends_with(".html") {
            let uri = format!("package://{package}/{path}");
            let markup = read(&root.join(path))?;
            let markup = inline_stylesheets(root, path, &markup)?;
            let markup = with_package_base_styles(&markup);
            acacia_ui_compiler::compile_ui_document(&uri, &markup, &manifest)
                .map_err(|errors| format!("{uri}:\n{errors}"))?
                .to_bytes()
        } else {
            std::fs::read(root.join(path)).map_err(|error| format!("{}: {error}", root.join(path).display()))?
        };
        let prepared = out.join(path);
        std::fs::create_dir_all(prepared.parent().expect("a prepared asset has a folder"))
            .map_err(|error| format!("{}: {error}", prepared.display()))?;
        std::fs::write(&prepared, bytes).map_err(|error| format!("{}: {error}", prepared.display()))?;
    }
    Ok(assets)
}

/// The `.html` documents and `.png` images under `folder`, by their
/// '/'-separated paths from the asset root.
fn collect_assets(folder: &Path, prefix: &str, assets: &mut Vec<String>) -> Result<(), String> {
    let entries = std::fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", folder.display()))?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| format!("{} is not UTF-8", entry.path().display()))?;
        let path = format!("{prefix}{name}");
        if entry.path().is_dir() {
            collect_assets(&entry.path(), &format!("{path}/"), assets)?;
        } else if name.ends_with(".html") || name.ends_with(".png") {
            assets.push(path);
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

/// Prepend the shared borderless package theme stylesheet before any document
/// rules so package panels inherit tokens and control defaults while keeping
/// local rules higher in cascade order.
fn with_package_base_styles(markup: &str) -> String {
    let base = format!("<style>{}</style>", acacia_editor_theme::PACKAGE_BASE_CSS);
    if let Some(after_head) = tag_end(markup, "head") {
        return insert_at(markup, after_head, &base);
    }
    let wrapped = format!("<head>{base}</head>");
    if let Some(after_html) = tag_end(markup, "html") {
        return insert_at(markup, after_html, &wrapped);
    }
    format!("{wrapped}{markup}")
}

fn tag_end(markup: &str, tag: &str) -> Option<usize> {
    let lower = markup.to_ascii_lowercase();
    let needle = format!("<{tag}");
    let mut offset = 0;
    while let Some(rel) = lower[offset..].find(&needle) {
        let start = offset + rel;
        let next = lower.as_bytes().get(start + needle.len()).copied();
        if matches!(next, Some(b'>' | b' ' | b'\t' | b'\r' | b'\n')) {
            return markup[start..].find('>').map(|end| start + end + 1);
        }
        offset = start + needle.len();
    }
    None
}

fn insert_at(markup: &str, index: usize, snippet: &str) -> String {
    let mut out = String::with_capacity(markup.len() + snippet.len());
    out.push_str(&markup[..index]);
    out.push_str(snippet);
    out.push_str(&markup[index..]);
    out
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
