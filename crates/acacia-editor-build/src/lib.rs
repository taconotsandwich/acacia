//! Build-script support for engine package editor crates.
//!
//! A package's editor embeds its UI documents and tool icons: its build
//! script prepares them with [`compile_package_editor_assets`], and the crate
//! embeds each one with `acacia_editor_rs::package_asset!("<path>")`. The
//! editor then loads it as `package://<package>/<path>`, in every editor that
//! links the crate.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::{Path, PathBuf};

/// Failure preparing a package crate's embedded editor assets.
#[derive(Debug)]
pub enum PrepareAssetsError {
    InvalidPackageId {
        package: String,
    },
    AuthoringManifest(Box<dyn std::error::Error + Send + Sync>),
    IO {
        path: PathBuf,
        source: std::io::Error,
    },
    NonUtf8Path {
        path: PathBuf,
    },
    InvalidStylesheetHref {
        document: String,
        href: String,
    },
    MissingStylesheetLink {
        document: String,
        href: String,
    },
    Compile {
        uri: String,
        source: acacia_ui_compiler::UICompileErrors,
    },
    Encode {
        uri: String,
        source: acacia_node::NodeError,
    },
}

impl fmt::Display for PrepareAssetsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPackageId { package } => write!(f, "'{package}' is not an engine package id"),
            Self::AuthoringManifest(source) => write!(f, "the engine authoring manifest: {source}"),
            Self::IO { path, source } => write!(f, "{}: {source}", path.display()),
            Self::NonUtf8Path { path } => write!(f, "{} is not UTF-8", path.display()),
            Self::InvalidStylesheetHref { document, href } => {
                write!(
                    f,
                    "{document}: stylesheet '{href}' must be a path inside the package's editor assets"
                )
            }
            Self::MissingStylesheetLink { document, href } => {
                write!(f, "{document}: cannot find the <link> to '{href}'")
            }
            Self::Compile { uri, source } => write!(f, "{uri}:\n{source}"),
            Self::Encode { uri, source } => write!(f, "{uri}: {source}"),
        }
    }
}

impl std::error::Error for PrepareAssetsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AuthoringManifest(source) => Some(source.as_ref()),
            Self::IO { source, .. } => Some(source),
            Self::Compile { source, .. } => Some(source),
            Self::Encode { source, .. } => Some(source),
            Self::InvalidPackageId { .. }
            | Self::NonUtf8Path { .. }
            | Self::InvalidStylesheetHref { .. }
            | Self::MissingStylesheetLink { .. } => None,
        }
    }
}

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
pub fn prepare_assets(package: &str, root: &Path, out: &Path) -> Result<Vec<String>, PrepareAssetsError> {
    if package.is_empty()
        || !package
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(PrepareAssetsError::InvalidPackageId {
            package: package.to_owned(),
        });
    }
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .map_err(|source| PrepareAssetsError::AuthoringManifest(Box::new(source)))?;
    let mut assets = Vec::new();
    collect_assets(root, "", &mut assets)?;
    assets.sort();
    for path in &assets {
        let bytes = if path.ends_with(".html") {
            let uri = format!("package://{package}/{path}");
            let markup = read(&root.join(path))?;
            let markup = inline_stylesheets(root, path, &markup)?;
            let markup = with_package_base_styles(&markup);
            let asset = acacia_ui_compiler::compile_ui_document(&uri, &markup, &manifest).map_err(|source| {
                PrepareAssetsError::Compile {
                    uri: uri.clone(),
                    source,
                }
            })?;
            acacia_node::binary::write::write_binary(&asset.0)
                .map_err(|source| PrepareAssetsError::Encode { uri, source })?
        } else {
            let source_path = root.join(path);
            std::fs::read(&source_path).map_err(|source| PrepareAssetsError::IO {
                path: source_path,
                source,
            })?
        };
        let prepared = out.join(path);
        std::fs::create_dir_all(prepared.parent().expect("a prepared asset has a folder")).map_err(|source| {
            PrepareAssetsError::IO {
                path: prepared.clone(),
                source,
            }
        })?;
        std::fs::write(&prepared, bytes).map_err(|source| PrepareAssetsError::IO { path: prepared, source })?;
    }
    Ok(assets)
}

/// The `.html` documents and `.png` images under `folder`, by their
/// '/'-separated paths from the asset root.
fn collect_assets(folder: &Path, prefix: &str, assets: &mut Vec<String>) -> Result<(), PrepareAssetsError> {
    let entries = std::fs::read_dir(folder).map_err(|source| PrepareAssetsError::IO {
        path: folder.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| PrepareAssetsError::IO {
            path: folder.to_path_buf(),
            source,
        })?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| PrepareAssetsError::NonUtf8Path { path: entry.path() })?;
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
fn inline_stylesheets(root: &Path, document: &str, markup: &str) -> Result<String, PrepareAssetsError> {
    let folder = Path::new(document).parent().unwrap_or(Path::new(""));
    let source = acacia_ui_compiler::parse_ui_source(markup);
    let mut inlined = markup.to_owned();
    for href in source.stylesheet_links() {
        let path = if let Some(rel) = href.strip_prefix("package://acacia-graph/") {
            if rel.is_empty() || rel.contains('\\') || rel.split('/').any(|part| matches!(part, "" | "." | "..")) {
                return Err(PrepareAssetsError::InvalidStylesheetHref {
                    document: document.to_owned(),
                    href: href.to_owned(),
                });
            }
            let manifest_dir =
                PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set"));
            let shared = manifest_dir
                .parent()
                .expect("package crate lives under crates/")
                .join("acacia-graph-editor/editor-assets")
                .join(rel);
            println!("cargo:rerun-if-changed={}", shared.display());
            shared
        } else {
            if href.contains("://")
                || href.starts_with('/')
                || href.contains('\\')
                || href.split('/').any(|part| matches!(part, "" | "." | ".."))
            {
                return Err(PrepareAssetsError::InvalidStylesheetHref {
                    document: document.to_owned(),
                    href: href.to_owned(),
                });
            }
            root.join(folder).join(href)
        };
        let stylesheet = read(&path)?;
        let tag = link_tag(&inlined, href)
            .ok_or_else(|| PrepareAssetsError::MissingStylesheetLink {
                document: document.to_owned(),
                href: href.to_owned(),
            })?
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
    lower.match_indices(&needle).find_map(|(start, _)| {
        let after = lower.get(start + needle.len()..)?.as_bytes().first().copied()?;
        if after == b'>' || after.is_ascii_whitespace() {
            markup[start..].find('>').map(|end| start + end + 1)
        } else {
            None
        }
    })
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

fn read(path: &Path) -> Result<String, PrepareAssetsError> {
    std::fs::read_to_string(path).map_err(|source| PrepareAssetsError::IO {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
