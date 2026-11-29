//! The seams an engine package's editor code registers into, so core editor
//! code reaches it without naming the package. Each seam is a linkme slice:
//! an entry exists only in binaries that link the package's code, and every
//! lookup walks the entries sorted by package, so link order never shows.

use std::path::Path;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};
use acacia_import::ProjectImportService;
use acacia_node::{NodeFile, TransformData2D, TransformData3D};
use image::RgbaImage;

use crate::data_fields::DataFieldDescriptor;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::InspectorRow;
use crate::presentation::preview::AssetPreviewSelection;
use crate::project::{AssetDocument, AssetFilesystemOperation, EditorProjectError};
use crate::session::{EditorCommandResult, EditorSession};
use crate::state::{
    AssetEntry, EditorPanelSnapshot, EditorState, EditorStateError, InspectorField,
};

/// What a package reads from files the session does not own, written into
/// the snapshot after the core facts.
pub trait FileFact: Send {
    fn fill(self: Box<Self>, snapshot: &mut EditorPanelSnapshot);
}

pub struct FileFactsProvider {
    pub package: &'static str,
    /// The fact as the files are now, or `None` when the package has none.
    pub read: fn(&EditorSession) -> Option<Box<dyn FileFact>>,
    /// The fact `snapshot` shows, so a test build can rebuild a snapshot
    /// without touching the disk.
    pub of: fn(&EditorPanelSnapshot) -> Option<Box<dyn FileFact>>,
}

#[linkme::distributed_slice]
pub static FILE_FACTS: [FileFactsProvider];

/// An asset kind a package owns.
pub struct AssetKindProvider {
    pub package: &'static str,
    pub claim: AssetKindClaim,
    /// The inspector rows of an asset: `(project_dir, registry_path,
    /// registry_kind)`, empty when the asset is not of this kind.
    pub inspector_fields: fn(&Path, &str, &str) -> Vec<InspectorField>,
}

/// Which field edits an asset kind takes, and how it journals them.
pub enum AssetKindClaim {
    /// Every field of a `.acaciadata` source whose `type` header passes.
    TypeHeader(fn(&str) -> bool, SetAssetField),
    /// The fields whose key starts with this prefix, whatever the source,
    /// for a kind whose source has no `type` header.
    FieldKey(&'static str, SetAssetField),
    /// None: the kind only adds inspector rows, and its fields' edits take
    /// the data and material paths.
    Nothing,
}

/// Journal one field edit of a claimed asset: `(service, state, document,
/// asset_id, field_key, value)`.
pub type SetAssetField = fn(
    &ProjectImportService,
    &mut EditorState,
    AssetDocument,
    &str,
    &str,
    &str,
) -> Result<AssetFilesystemOperation, EditorProjectError>;

#[linkme::distributed_slice]
pub static ASSET_KINDS: [AssetKindProvider];

/// A kind of asset a package can create, from the asset browser and from the
/// kind's create route.
pub struct NewAssetProvider {
    pub package: &'static str,
    pub kind: &'static str,
    /// Create an asset named `name`; returns the result and the new path.
    pub create: fn(&mut EditorSession, &str) -> (EditorCommandResult, Option<String>),
    /// The kind's create route, for a kind that has one.
    pub create_route: Option<fn(&mut EditorSession, &EditorHostRequest) -> EditorHostResponse>,
}

#[linkme::distributed_slice]
pub static NEW_ASSETS: [NewAssetProvider];

/// Inspector rows a package keeps in the session rather than in a file, so
/// their edits are not journaled.
pub struct SessionFieldProvider {
    pub package: &'static str,
    /// The prefix of the field keys the package owns.
    pub prefix: &'static str,
    /// Set `(asset_id, field_key, value)`.
    pub set: fn(&mut EditorSession, &str, &str, &str) -> EditorCommandResult,
}

#[linkme::distributed_slice]
pub static SESSION_FIELDS: [SessionFieldProvider];

/// A preview that shows a package's subject on the world at a time, without
/// writing its source.
pub struct ScenePreviewProvider {
    pub package: &'static str,
    /// The authoring scene with the subject evaluated at `time`.
    pub scene_at: fn(&EditorSession, f32) -> Result<NodeFile, EditorStateError>,
    /// Move the preview to `time`, opening it when it is not open.
    pub scrub: fn(&mut EditorSession, f32),
    pub stop: fn(&mut EditorSession),
    /// The time the open preview shows.
    pub time: fn(&EditorSession) -> Option<f32>,
}

#[linkme::distributed_slice]
pub static SCENE_PREVIEWS: [ScenePreviewProvider];

/// The Asset Preview panel's title, detail, hint and whether it renders.
pub type AssetPreviewContext = (String, String, String, bool);

/// A package's say over the Asset Preview panel.
pub struct AssetPreviewProvider {
    pub package: &'static str,
    /// The panel's caption while the package's own preview is the one shown.
    pub context: fn(&EditorPanelSnapshot) -> Option<AssetPreviewContext>,
    /// Whether the panel renders `asset` by itself.
    pub renders: fn(&AssetEntry, bool) -> bool,
}

#[linkme::distributed_slice]
pub static ASSET_PREVIEWS: [AssetPreviewProvider];

/// A package's view of an asset's structure in the Asset Structure panel.
pub struct AssetStructureProvider {
    pub package: &'static str,
    /// The structure of the selected asset, when the package shows it.
    pub panel: fn(&EditorPanelSnapshot) -> Option<AssetStructurePanel>,
    /// The inspector rows of the structure element `selected` names.
    pub inspector_rows: fn(&EditorPanelSnapshot, &str) -> Vec<InspectorRow>,
}

#[linkme::distributed_slice]
pub static ASSET_STRUCTURES: [AssetStructureProvider];

/// One box of a viewport marker preview, in model space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewMarker {
    pub position: [f32; 3],
    /// A unit quaternion, `[x, y, z, w]`.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    /// An index into the viewport's marker palette.
    pub color: usize,
}

/// The markers of one preview and the bounds the viewport frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreviewMarkers {
    pub markers: Vec<PreviewMarker>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

/// What a package shows in the viewport for the selected asset.
pub enum PackageViewportPreview<'a> {
    /// An empty world, named by its context.
    Empty(&'static str),
    /// Markers on an empty world. The viewport frames them again only when
    /// `subject` changes, and rebuilds them only when `content` does.
    Markers {
        world: &'static str,
        subject: String,
        content: String,
        markers: Box<dyn FnOnce() -> Option<PreviewMarkers> + 'a>,
    },
    /// A world the package authored. The viewport reloads it only when
    /// `content` changes; `highlight` is refreshed on every sync.
    World {
        world: &'static str,
        content: String,
        nodes: NodeFile,
        surface: PreviewSurface,
        highlight: Option<String>,
    },
    /// The preview the package claims cannot be built.
    Failed(String),
}

/// Where a package-authored preview world renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewSurface {
    /// The editor surface, at the panel's size.
    Editor,
    /// The runtime surface, at its own target size.
    Runtime { size: [u32; 2] },
}

/// A package's viewport preview of the selected asset.
pub struct ViewportPreviewProvider {
    pub package: &'static str,
    pub preview: for<'a> fn(
        &'a AssetPreviewSelection,
        &'a EditorPanelSnapshot,
    ) -> Option<PackageViewportPreview<'a>>,
}

#[linkme::distributed_slice]
pub static VIEWPORT_PREVIEWS: [ViewportPreviewProvider];

/// A package's asset browser preview of the assets it owns, decoded from
/// their source file.
pub struct ThumbnailDecoder {
    pub package: &'static str,
    /// Whether this decoder previews an asset: `(registry_kind,
    /// registry_path)`.
    pub claims: fn(&str, &str) -> bool,
    /// The full-size image the source file at the path shows, `None` when it
    /// cannot be decoded. The asset browser fits it to its thumbnail size.
    pub decode: fn(&Path) -> Option<RgbaImage>,
}

#[linkme::distributed_slice]
pub static THUMBNAIL_DECODERS: [ThumbnailDecoder];

/// The world transform of a 2D node, from its local transform and those of
/// its 2D ancestors, with the math of the package that owns 2D transforms.
pub struct WorldTransform2DProvider {
    pub package: &'static str,
    /// Compose `chain`, the local transforms root first and the node last;
    /// never empty.
    pub compose: fn(&[TransformData2D]) -> TransformData2D,
}

#[linkme::distributed_slice]
pub static WORLD_TRANSFORMS_2D: [WorldTransform2DProvider];

/// The world transform of a 3D node, from its local transform and those of
/// its 3D ancestors, with the math of the package that owns 3D transforms.
pub struct WorldTransform3DProvider {
    pub package: &'static str,
    /// Compose `chain`, the local transforms root first and the node last;
    /// never empty.
    pub compose: fn(&[TransformData3D]) -> TransformData3D,
}

#[linkme::distributed_slice]
pub static WORLD_TRANSFORMS_3D: [WorldTransform3DProvider];

/// An engine data type a package owns that no project code declares, with
/// the fields a new asset of it starts with.
pub struct BuiltinDataSchemaProvider {
    pub package: &'static str,
    /// The type's name: the last segment of its header.
    pub name: &'static str,
    pub fields: fn() -> Vec<DataFieldDescriptor>,
}

#[linkme::distributed_slice]
pub static BUILTIN_DATA_SCHEMAS: [BuiltinDataSchemaProvider];

fn by_package<T>(entries: &'static [T], package: fn(&T) -> &'static str) -> Vec<&'static T> {
    let mut sorted: Vec<&'static T> = entries.iter().collect();
    sorted.sort_by_key(|entry| package(entry));
    sorted
}

pub(crate) fn file_facts() -> Vec<&'static FileFactsProvider> {
    by_package(&FILE_FACTS, |provider| provider.package)
}

pub(crate) fn asset_kinds() -> Vec<&'static AssetKindProvider> {
    by_package(&ASSET_KINDS, |provider| provider.package)
}

pub(crate) fn session_field(field_key: &str) -> Option<&'static SessionFieldProvider> {
    by_package(&SESSION_FIELDS, |provider| provider.package)
        .into_iter()
        .find(|provider| field_key.starts_with(provider.prefix))
}

pub(crate) fn new_asset(kind: &str) -> Option<&'static NewAssetProvider> {
    by_package(&NEW_ASSETS, |provider| provider.package)
        .into_iter()
        .find(|provider| provider.kind == kind)
}

/// The 2D world transform composer, when this build links one.
pub(crate) fn world_transform_2d() -> Option<&'static WorldTransform2DProvider> {
    by_package(&WORLD_TRANSFORMS_2D, |provider| provider.package)
        .into_iter()
        .next()
}

/// The 3D world transform composer, when this build links one.
pub(crate) fn world_transform_3d() -> Option<&'static WorldTransform3DProvider> {
    by_package(&WORLD_TRANSFORMS_3D, |provider| provider.package)
        .into_iter()
        .next()
}

/// The linked package data type named `name`.
pub(crate) fn builtin_data_schema(name: &str) -> Option<&'static BuiltinDataSchemaProvider> {
    by_package(&BUILTIN_DATA_SCHEMAS, |provider| provider.package)
        .into_iter()
        .find(|provider| provider.name == name)
}

/// `package`'s scene preview, when this build links one.
pub fn scene_preview(package: &str) -> Option<&'static ScenePreviewProvider> {
    SCENE_PREVIEWS
        .iter()
        .find(|provider| provider.package == package)
}

pub(crate) fn asset_previews() -> Vec<&'static AssetPreviewProvider> {
    by_package(&ASSET_PREVIEWS, |provider| provider.package)
}

pub(crate) fn asset_structures() -> Vec<&'static AssetStructureProvider> {
    by_package(&ASSET_STRUCTURES, |provider| provider.package)
}

/// The package previews of the selected asset, in package order.
pub fn viewport_previews<'a>(
    selection: &'a AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> impl Iterator<Item = PackageViewportPreview<'a>> + 'a {
    by_package(&VIEWPORT_PREVIEWS, |provider| provider.package)
        .into_iter()
        .filter_map(move |provider| (provider.preview)(selection, snapshot))
}

/// The decoder that previews the asset of `kind` at `path`, when this build
/// links one.
pub fn thumbnail_decoder(kind: &str, path: &str) -> Option<&'static ThumbnailDecoder> {
    by_package(&THUMBNAIL_DECODERS, |decoder| decoder.package)
        .into_iter()
        .find(|decoder| (decoder.claims)(kind, path))
}

#[derive(Clone, Copy)]
pub enum SessionEvent<'a> {
    AssetSelected(&'a str),
    SelectionChanged,
    AssetsChanged,
    HistoryReplayed(Option<&'a crate::EditorHistoryReplay>),
}
pub struct SessionLifecycleHooks {
    pub package: &'static str,
    pub event: for<'a> fn(&mut EditorSession, SessionEvent<'a>) -> Option<EditorCommandResult>,
}
#[linkme::distributed_slice]
pub static SESSION_LIFECYCLE_HOOKS: [SessionLifecycleHooks];

pub struct NewAssetTemplateProvider {
    pub package: &'static str,
    pub kind: &'static str,
    pub folder: &'static str,
    pub name: fn(&EditorSession, &str) -> Option<String>,
    pub create: fn(&mut EditorSession, &str, &str) -> (EditorCommandResult, Option<String>),
}
#[linkme::distributed_slice]
pub static NEW_ASSET_TEMPLATES: [NewAssetTemplateProvider];

pub(crate) fn new_asset_template(kind: &str) -> Option<&'static NewAssetTemplateProvider> {
    by_package(&NEW_ASSET_TEMPLATES, |provider| provider.package)
        .into_iter()
        .find(|provider| provider.kind == kind)
}

pub struct AssetInspectorRows {
    pub rows: Vec<InspectorRow>,
    pub target: Option<crate::presentation::inspector::InspectorTarget>,
    pub selection: crate::presentation::AssetElementSelection,
    pub collapsed: bool,
    pub focused: bool,
}
pub struct AssetInspectorProvider {
    pub package: &'static str,
    pub rows: fn(&EditorPanelSnapshot, &AssetStructurePanel) -> Option<AssetInspectorRows>,
    pub target_asset: fn(&EditorPanelSnapshot) -> Option<&AssetEntry>,
}
#[linkme::distributed_slice]
pub static ASSET_INSPECTORS: [AssetInspectorProvider];

pub(crate) fn asset_inspectors() -> Vec<&'static AssetInspectorProvider> {
    by_package(&ASSET_INSPECTORS, |provider| provider.package)
}
pub struct InspectorEditProvider {
    pub package: &'static str,
    pub claims: fn(&InspectorRow) -> bool,
    pub set: fn(
        &mut EditorSession,
        &crate::presentation::inspector::InspectorPanel,
        &InspectorRow,
        &str,
        &str,
    ) -> EditorCommandResult,
}
#[linkme::distributed_slice]
pub static INSPECTOR_EDITS: [InspectorEditProvider];
pub(crate) fn inspector_edit(row: &InspectorRow) -> Option<&'static InspectorEditProvider> {
    by_package(&INSPECTOR_EDITS, |provider| provider.package)
        .into_iter()
        .find(|provider| (provider.claims)(row))
}

pub enum AssetStructureAction<'a> {
    Insert { parent: &'a str, template: &'a str },
    Duplicate(&'a str),
    Delete(&'a str),
}
pub struct AssetStructureEditingProvider {
    pub package: &'static str,
    pub kind: &'static str,
    pub move_element:
        fn(&mut EditorSession, &str, &str, &str, crate::state::DropPosition) -> EditorCommandResult,
    pub rename_element: fn(&mut EditorSession, &str, &str, &str) -> EditorCommandResult,
    pub edit: for<'a> fn(&mut EditorSession, &str, AssetStructureAction<'a>) -> EditorCommandResult,
}
#[linkme::distributed_slice]
pub static ASSET_STRUCTURE_EDITING: [AssetStructureEditingProvider];
pub(crate) fn asset_structure_editing(
    panel: &AssetStructurePanel,
) -> Option<&'static AssetStructureEditingProvider> {
    by_package(&ASSET_STRUCTURE_EDITING, |provider| provider.package)
        .into_iter()
        .find(|provider| {
            panel.kind
                == crate::presentation::asset_structure::AssetStructureKind::Package(provider.kind)
        })
}
pub struct InspectorActionProvider {
    pub package: &'static str,
    pub action: fn(&mut EditorSession, &InspectorRow, &str) -> Option<EditorCommandResult>,
}
#[linkme::distributed_slice]
pub static INSPECTOR_ACTIONS: [InspectorActionProvider];

pub struct AssetSourcePreviewProvider {
    pub package: &'static str,
    pub read: fn(&EditorPanelSnapshot, &AssetEntry) -> Option<String>,
}
#[linkme::distributed_slice]
pub static ASSET_SOURCE_PREVIEWS: [AssetSourcePreviewProvider];

pub struct AssetSourceProvider {
    pub package: &'static str,
    pub kind: &'static str,
    pub path: fn(&str) -> Option<String>,
}
#[linkme::distributed_slice]
pub static ASSET_SOURCES: [AssetSourceProvider];

pub fn asset_source_path(kind: &str, path: &str) -> Option<String> {
    by_package(&ASSET_SOURCES, |provider| provider.package)
        .into_iter()
        .filter(|provider| provider.kind == kind)
        .find_map(|provider| (provider.path)(path))
}
