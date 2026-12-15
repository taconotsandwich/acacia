//! The UI documents editor code shows in its windows.
//!
//! An editor plugin keeps the HTML and CSS of its windows in the project's
//! editor folders. The project's import compiles them as it compiles every
//! other UI document, a player build leaves them out, and the editor loads
//! them here by the asset id a game document is loaded by.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_asset::{AssetRegistry, FailedLoad, ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_editor_host::editor_services::EditorServices;
use acacia_ui_core::CompiledUIDocument;

/// Why an editor UI document did not load: the error a window shows and,
/// when the document's imported output does not decode, the load the import
/// service can import again from source.
#[derive(Debug)]
pub(crate) struct LoadFailure {
    error: Box<EditorUiDocumentError>,
    undecodable: Option<FailedLoad>,
}

impl From<EditorUiDocumentError> for LoadFailure {
    fn from(error: EditorUiDocumentError) -> Self {
        Self {
            error: Box::new(error),
            undecodable: None,
        }
    }
}

impl LoadFailure {
    /// The failure of the output the editor target publishes for `id`, whose
    /// bytes do not decode.
    fn undecodable(store: &ProjectImportStore, id: AssetId, error: EditorUiDocumentError) -> Self {
        Self {
            undecodable: store.failed_load(&ImportTarget::editor(), id, error.to_string()),
            error: Box::new(error),
        }
    }

    /// The error a window shows, once an output that does not decode is
    /// queued to be imported again from source. The reimport moves the
    /// document's revision on, so the window loads it again.
    fn report(self, services: &EditorServices) -> EditorUiDocumentError {
        if let Some(failed) = self.undecodable {
            services.request_failed_load_retry(failed);
        }
        *self.error
    }
}

/// The document `id` names, the stylesheet each of its links names, and,
/// when asked for, each linked sheet, `None` where a link names none or its
/// sheet has no import.
fn read_editor_ui_document(
    project_root: &Path,
    id: AssetId,
    load_stylesheets: bool,
) -> Result<LinkedEditorUiDocument, LoadFailure> {
    let store = ProjectImportStore::open(project_root)
        .map_err(|source| EditorUiDocumentError::OpenProjectImports(Box::new(source)))?;
    let entry = store
        .registry()
        .lookup(id)
        .ok_or(EditorUiDocumentError::AssetNotInProject { id })?;
    if entry.type_name() != CompiledUIDocument::TYPE_NAME {
        return Err(EditorUiDocumentError::NotUiDocument {
            path: entry.path().to_owned(),
            actual_type: entry.type_name().to_owned(),
        }
        .into());
    }
    let bytes = store
        .read_output(&ImportTarget::editor(), id)
        .map_err(|source| EditorUiDocumentError::ReadDocument {
            path: entry.path().to_owned(),
            source: Box::new(source),
        })?
        .ok_or_else(|| EditorUiDocumentError::NotImported {
            path: entry.path().to_owned(),
        })?;
    let document = CompiledUIDocument::from_bytes(&bytes).map_err(|source| {
        LoadFailure::undecodable(
            &store,
            id,
            EditorUiDocumentError::DecodeDocument {
                path: entry.path().to_owned(),
                source,
            },
        )
    })?;
    let stylesheets = linked_stylesheets(store.registry(), entry.path(), &document);
    let parsed_stylesheets = if load_stylesheets {
        load_linked_stylesheets(&store, &stylesheets)?
    } else {
        Vec::new()
    };
    Ok((document, stylesheets, parsed_stylesheets))
}

type LinkedEditorUiDocument = (
    CompiledUIDocument,
    Vec<Option<AssetId>>,
    Vec<Option<acacia_ui_style::Stylesheet>>,
);

fn load_linked_stylesheets(
    store: &ProjectImportStore,
    stylesheets: &[Option<AssetId>],
) -> Result<Vec<Option<acacia_ui_style::Stylesheet>>, LoadFailure> {
    let mut loaded = Vec::new();
    for css_id in stylesheets {
        let Some(css_id) = css_id else {
            loaded.push(None);
            continue;
        };
        let Some(bytes) = store.read_output(&ImportTarget::editor(), *css_id).map_err(|source| {
            EditorUiDocumentError::ReadStylesheet {
                id: *css_id,
                source: Box::new(source),
            }
        })?
        else {
            loaded.push(None);
            continue;
        };
        let css = String::from_utf8(bytes).map_err(|source| {
            LoadFailure::undecodable(
                store,
                *css_id,
                EditorUiDocumentError::StylesheetNotUtf8 { id: *css_id, source },
            )
        })?;
        let (stylesheet, _) = acacia_ui_style::parse_stylesheet_with_diagnostics(&css);
        loaded.push(Some(stylesheet));
    }
    Ok(loaded)
}

/// The asset of the stylesheet each of `document`'s links names, in tree
/// order, each relative `href` resolved from the folder of the document at
/// `document_path`, as the UI runtime resolves it.
fn linked_stylesheets(
    registry: &AssetRegistry,
    document_path: &str,
    document: &CompiledUIDocument,
) -> Vec<Option<AssetId>> {
    document
        .stylesheet_links()
        .iter()
        .map(|link| {
            let path = linked_path(document_path, document.string(link.href))?;
            registry.lookup_by_path(&path).map(|entry| entry.id())
        })
        .collect()
}

/// The project path the relative `href` names from the document at
/// `document_path`, or `None` for an href with a scheme or a root, or one
/// that climbs out of the project.
fn linked_path(document_path: &str, href: &str) -> Option<String> {
    if href.contains("://") || href.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = document_path.split('/').collect();
    parts.pop();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// A loaded editor UI document and the revision it was loaded at.
pub struct EditorUiDocument {
    pub document: CompiledUIDocument,
    pub revision: u64,
}

/// The editor UI documents the editor has loaded, each with a revision that
/// moves on whenever the import changes or removes it, or a stylesheet it
/// links.
///
/// A window that shows a document keeps the revision it loaded and loads the
/// document again once [`EditorUiDocuments::revision`] reports another, the
/// way a game document is mounted again when its asset reloads.
#[derive(Default)]
pub struct EditorUiDocuments {
    followed: HashMap<AssetId, FollowedDocument>,
}

#[derive(Default)]
struct FollowedDocument {
    revision: u64,
    /// The stylesheets the document linked when it last loaded, which a
    /// window applies with it.
    stylesheets: Vec<AssetId>,
}

impl EditorUiDocuments {
    /// Load the document `id` names from the editor's import of the project, and
    /// follow its changes from now on. A document that fails to load is
    /// followed too, so a window showing the error learns when to try again.
    pub fn load(&mut self, project_root: &Path, id: AssetId) -> Result<EditorUiDocument, LoadFailure> {
        let followed = self.followed.entry(id).or_default();
        let (document, stylesheets, _) = read_editor_ui_document(project_root, id, false)?;
        followed.stylesheets = stylesheets.into_iter().flatten().collect();
        Ok(EditorUiDocument {
            document,
            revision: followed.revision,
        })
    }

    pub fn load_with_stylesheets(
        &mut self,
        project_root: &Path,
        id: AssetId,
    ) -> Result<(EditorUiDocument, Vec<Option<acacia_ui_style::Stylesheet>>), LoadFailure> {
        let followed = self.followed.entry(id).or_default();
        let (document, stylesheets, parsed) = read_editor_ui_document(project_root, id, true)?;
        followed.stylesheets = stylesheets.into_iter().flatten().collect();
        Ok((
            EditorUiDocument {
                document,
                revision: followed.revision,
            },
            parsed,
        ))
    }

    /// The current revision of a document the editor has loaded.
    pub fn revision(&self, id: AssetId) -> Option<u64> {
        self.followed.get(&id).map(|followed| followed.revision)
    }

    /// Move on every loaded document the import changed or removed, along
    /// with every one that links a stylesheet the import changed or removed.
    pub fn refresh_imported_assets(&mut self, changed: &[AssetId], removed: &[AssetId]) {
        let touched: HashSet<&AssetId> = changed.iter().chain(removed).collect();
        for (id, followed) in &mut self.followed {
            if touched.contains(id)
                || followed
                    .stylesheets
                    .iter()
                    .any(|stylesheet| touched.contains(stylesheet))
            {
                followed.revision += 1;
            }
        }
    }
}

#[derive(Debug)]
pub enum EditorUiDocumentError {
    NoProjectOpen,
    OpenImportStore(Box<acacia_asset::AssetRegistryError>),
    OpenProjectImports(Box<acacia_asset::AssetRegistryError>),
    NotInRegistry {
        path: String,
    },
    AssetNotInProject {
        id: AssetId,
    },
    NotUiDocument {
        path: String,
        actual_type: String,
    },
    ReadDocument {
        path: String,
        source: Box<acacia_asset::AssetRegistryError>,
    },
    NotImported {
        path: String,
    },
    DecodeDocument {
        path: String,
        source: acacia_ui_core::CompiledUIDocumentError,
    },
    ReadStylesheet {
        id: AssetId,
        source: Box<acacia_asset::AssetRegistryError>,
    },
    StylesheetNotUtf8 {
        id: AssetId,
        source: std::string::FromUtf8Error,
    },
    PackageAsset(Box<acacia_editor_host::editor_services::ExtensionServiceError>),
    DecodePackageDocument {
        path: String,
        source: acacia_ui_core::CompiledUIDocumentError,
    },
}

impl std::fmt::Display for EditorUiDocumentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoProjectOpen => f.write_str("No project is open"),
            Self::OpenImportStore(source) => write!(f, "{source}"),
            Self::OpenProjectImports(source) => write!(f, "cannot open the project's imports: {source}"),
            Self::NotInRegistry { path } => write!(f, "Editor UI document '{path}' is not in the asset registry"),
            Self::AssetNotInProject { id } => write!(f, "asset {id} is not in the project"),
            Self::NotUiDocument { path, actual_type } => write!(f, "'{path}' is a {actual_type}, not a UI document"),
            Self::ReadDocument { path, source } => write!(f, "cannot read UI document '{path}': {source}"),
            Self::NotImported { path } => write!(f, "UI document '{path}' has not been imported"),
            Self::DecodeDocument { path, source } | Self::DecodePackageDocument { path, source } => {
                write!(f, "UI document '{path}' does not decode: {source}")
            }
            Self::ReadStylesheet { id, source } => write!(f, "cannot read linked stylesheet '{id}': {source}"),
            Self::StylesheetNotUtf8 { id, source } => write!(f, "linked stylesheet '{id}' is not UTF-8: {source}"),
            Self::PackageAsset(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for EditorUiDocumentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::OpenImportStore(source)
            | Self::OpenProjectImports(source)
            | Self::ReadDocument { source, .. }
            | Self::ReadStylesheet { source, .. } => Some(source.as_ref()),
            Self::PackageAsset(source) => Some(source.as_ref()),
            Self::DecodeDocument { source, .. } | Self::DecodePackageDocument { source, .. } => Some(source),
            Self::StylesheetNotUtf8 { source, .. } => Some(source),
            Self::NoProjectOpen
            | Self::NotInRegistry { .. }
            | Self::AssetNotInProject { .. }
            | Self::NotUiDocument { .. }
            | Self::NotImported { .. } => None,
        }
    }
}

#[linkme::distributed_slice(acacia_editor_ui::managed_windows::WINDOW_FRONTENDS)]
static WINDOWS: acacia_editor_ui::managed_windows::WindowFrontend = acacia_editor_ui::managed_windows::WindowFrontend {
    install: crate::presentation::install,
    load: |services, path, previous| {
        load_window_document(services, path, previous)
            .map(|loaded| loaded.map(|(asset, loaded)| (asset, loaded.document, loaded.revision)))
            .map_err(acacia_editor_ui::managed_windows::WindowDocumentLoadError::new)
    },
    load_preview: |services, path, previous| {
        load_preview_document(services, path, previous)
            .map(|loaded| {
                loaded.map(|(asset, loaded, stylesheets)| (asset, loaded.document, stylesheets, loaded.revision))
            })
            .map_err(acacia_editor_ui::managed_windows::WindowDocumentLoadError::new)
    },
};

const IMPORTS: acacia_editor_host::editor_services::ImportObserver =
    acacia_editor_host::editor_services::ImportObserver {
        changed: |services, changed, removed| {
            services
                .domain::<std::cell::RefCell<EditorUiDocuments>>()
                .borrow_mut()
                .refresh_imported_assets(changed, removed);
        },
    };

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(IMPORTS);
}

pub fn load_window_document(
    services: &acacia_editor_host::editor_services::EditorServices,
    path: &str,
    previous: Option<(acacia_core::AssetId, u64)>,
) -> Result<Option<(acacia_core::AssetId, EditorUiDocument)>, EditorUiDocumentError> {
    if path.starts_with(acacia_editor_rs::PACKAGE_SCHEME) {
        return load_package_document(services, path, previous);
    }
    let Some((id, root)) = lookup_project_document(services, path)? else {
        return Ok(None);
    };
    let cache = services.domain::<std::cell::RefCell<EditorUiDocuments>>();
    let mut documents = cache.borrow_mut();
    if previous.is_some_and(|(old_id, revision)| old_id == id && documents.revision(id) == Some(revision)) {
        return Ok(None);
    }
    documents
        .load(&root, id)
        .map(|document| Some((id, document)))
        .map_err(|failure| failure.report(services))
}

/// A document a preview shows and, for each of its stylesheet links in tree
/// order, the linked sheet, or `None` where the link names no sheet or its
/// sheet has no import.
type PreviewDocument = (
    acacia_core::AssetId,
    EditorUiDocument,
    Vec<Option<acacia_ui_style::Stylesheet>>,
);

pub fn load_preview_document(
    services: &acacia_editor_host::editor_services::EditorServices,
    path: &str,
    previous: Option<(acacia_core::AssetId, u64)>,
) -> Result<Option<PreviewDocument>, EditorUiDocumentError> {
    if path.starts_with(acacia_editor_rs::PACKAGE_SCHEME) {
        return load_package_document(services, path, previous).map(|opt| opt.map(|(id, doc)| (id, doc, Vec::new())));
    }
    let Some((id, root)) = lookup_project_document(services, path)? else {
        return Ok(None);
    };
    let cache = services.domain::<std::cell::RefCell<EditorUiDocuments>>();
    let mut documents = cache.borrow_mut();
    if previous.is_some_and(|(old_id, revision)| old_id == id && documents.revision(id) == Some(revision)) {
        return Ok(None);
    }
    documents
        .load_with_stylesheets(&root, id)
        .map(|(document, stylesheets)| Some((id, document, stylesheets)))
        .map_err(|failure| failure.report(services))
}

fn lookup_project_document(
    services: &acacia_editor_host::editor_services::EditorServices,
    path: &str,
) -> Result<Option<(acacia_core::AssetId, std::path::PathBuf)>, EditorUiDocumentError> {
    let root = services.project_root().ok_or(EditorUiDocumentError::NoProjectOpen)?;
    let store = acacia_asset::ProjectImportStore::open(&root)
        .map_err(|source| EditorUiDocumentError::OpenImportStore(Box::new(source)))?;
    let id = store
        .registry()
        .lookup_by_path(path)
        .ok_or_else(|| EditorUiDocumentError::NotInRegistry { path: path.to_owned() })?
        .id();
    Ok(Some((id, root)))
}

/// A `package://<package>/<path>` document one of the running package
/// editors embeds. It is compiled into the editor, so it never changes
/// while the editor runs, and a window that shows it never reloads it.
fn load_package_document(
    services: &acacia_editor_host::editor_services::EditorServices,
    path: &str,
    previous: Option<(acacia_core::AssetId, u64)>,
) -> Result<Option<(acacia_core::AssetId, EditorUiDocument)>, EditorUiDocumentError> {
    let bytes = services
        .package_asset(path)
        .map_err(|source| EditorUiDocumentError::PackageAsset(Box::new(source)))?;
    let id = acacia_core::AssetId::from_stable_name(path);
    if previous.is_some_and(|(old_id, _)| old_id == id) {
        return Ok(None);
    }
    let document = acacia_ui_core::CompiledUIDocument::from_bytes(&bytes).map_err(|source| {
        EditorUiDocumentError::DecodePackageDocument {
            path: path.to_owned(),
            source,
        }
    })?;
    Ok(Some((id, EditorUiDocument { document, revision: 0 })))
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/editor_ui_documents.rs"]
mod tests;
