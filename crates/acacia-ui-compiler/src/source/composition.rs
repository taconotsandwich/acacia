use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{UISourceDocument, UISourceNodeKind, UISourceRange, parse_ui_source};
use crate::{UICompileError, UICompileErrorKind, UICompileErrors};

/// Read an entry document and its `<link rel="acacia-component" href="…">` files.
/// Imports contribute declarations and styles, never a second mounted body.
/// An import's styles cascade where its link is written, the way HTML Imports
/// apply an imported document's styles.
pub fn load_ui_source(path: &Path) -> Result<UISourceDocument, UICompileErrors> {
    let markup =
        std::fs::read_to_string(path).map_err(|error| failure(path, UISourceRange::default(), error.to_string()))?;
    resolve_ui_source(path, &markup)
}

/// Resolve a draft's imports relative to its file without writing the draft.
pub fn resolve_ui_source(path: &Path, markup: &str) -> Result<UISourceDocument, UICompileErrors> {
    let entry = path
        .canonicalize()
        .map_err(|error| failure(path, UISourceRange::default(), error.to_string()))?;
    let mut loader = Loader {
        source: UISourceDocument {
            nodes: Vec::new(),
            root: 0,
            documents: Vec::new(),
            imports_resolved: true,
            quirks: false,
            imports: Vec::new(),
        },
        active: HashSet::new(),
        loaded: HashSet::new(),
    };
    loader.visit(&entry, Some(markup))?;
    Ok(loader.source)
}

struct Loader {
    source: UISourceDocument,
    active: HashSet<PathBuf>,
    loaded: HashSet<PathBuf>,
}

impl Loader {
    fn visit(&mut self, path: &Path, draft: Option<&str>) -> Result<(), UICompileErrors> {
        if self.loaded.contains(path) {
            return Ok(());
        }
        let document = self.source.documents.len() as u32;
        self.source.documents.push(path.to_string_lossy().into_owned());
        self.active.insert(path.to_owned());
        let stored;
        let markup = match draft {
            Some(markup) => markup,
            None => {
                stored = std::fs::read_to_string(path)
                    .map_err(|error| failure(path, UISourceRange::default(), error.to_string()))?;
                &stored
            }
        };
        let mut parsed = parse_ui_source(markup);
        if document != 0 {
            validate_library(path, &parsed)?;
        }
        let mut imports = Vec::new();
        for index in parsed.elements_by_tag("link") {
            if !parsed
                .attribute(index, "rel")
                .is_some_and(|rel| rel.eq_ignore_ascii_case("acacia-component"))
            {
                continue;
            }
            let range = parsed.range(index).unwrap_or_default();
            let href = parsed.attribute(index, "href").unwrap_or("").trim();
            if href.is_empty() || href.contains([':', '#', '?']) || Path::new(href).is_absolute() {
                return Err(failure(
                    path,
                    range,
                    "component href must be a relative file path".into(),
                ));
            }
            let imported = path
                .parent()
                .unwrap_or(Path::new("."))
                .join(href)
                .canonicalize()
                .map_err(|error| failure(path, range, format!("{href}: {error}")))?;
            if self.active.contains(&imported) {
                return Err(failure(path, range, format!("component import cycle through {href}")));
            }
            if !self.loaded.contains(&imported) {
                imports.push((index, self.source.documents.len() as u32));
            }
            self.visit(&imported, None)?;
        }
        let offset = self.source.nodes.len() as u32;
        self.source
            .imports
            .extend(imports.into_iter().map(|(link, imported)| (link + offset, imported)));
        if document == 0 {
            self.source.quirks = parsed.quirks;
            self.source.root = parsed.root + offset;
        }
        for node in &mut parsed.nodes {
            node.document = document;
            node.parent = node.parent.map(|parent| parent + offset);
            for child in &mut node.children {
                *child += offset;
            }
        }
        self.source.nodes.extend(parsed.nodes);
        self.active.remove(path);
        self.loaded.insert(path.to_owned());
        Ok(())
    }
}

fn validate_library(path: &Path, source: &UISourceDocument) -> Result<(), UICompileErrors> {
    for tag in ["head", "body"] {
        for index in source.elements_by_tag(tag) {
            for child in &source.node(index).expect("source node").children {
                let node = source.node(*child).expect("source child");
                let valid = match &node.kind {
                    UISourceNodeKind::Text(text) => text.trim().is_empty(),
                    UISourceNodeKind::Element(element) => {
                        matches!(element.tag.as_str(), "acacia-component" | "template" | "style" | "link")
                    }
                };
                if !valid {
                    return Err(failure(
                        path,
                        node.range(),
                        "component files may contain component/template declarations, styles, and links".into(),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn failure(path: &Path, range: UISourceRange, reason: String) -> UICompileErrors {
    let document = path.to_string_lossy();
    UICompileErrors::new(
        document.as_ref(),
        vec![
            UICompileError::over(range, UICompileErrorKind::InvalidSourceImport { reason })
                .in_document(document.as_ref()),
        ],
    )
}
