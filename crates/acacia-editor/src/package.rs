//! The seams an engine package's editor code registers into, so core editor
//! code reaches it without naming the package. Composition roots register
//! their linked package editors explicitly. Lookups keep package order.

use std::path::Path;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};
use acacia_import::ProjectImportService;
use acacia_node::{NodeFile, TransformData2D, TransformData3D};
use acacia_project::play_plan::PlayPlan;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::data_fields::DataFieldDescriptor;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::InspectorRow;
use crate::presentation::preview::AssetPreviewSelection;
use crate::project::{AssetDocument, AssetFilesystemOperation, EditorProjectError};
use crate::session::{EditorCommandResult, EditorSession};
use crate::state::{AssetEntry, EditorPanelSnapshot, EditorState, EditorStateError, InspectorField};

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

/// Inspector rows a package keeps in the session rather than in a file, so
/// their edits are not journaled.
pub struct SessionFieldProvider {
    pub package: &'static str,
    /// The prefix of the field keys the package owns.
    pub prefix: &'static str,
    /// Set `(asset_id, field_key, value)`.
    pub set: fn(&mut EditorSession, &str, &str, &str) -> EditorCommandResult,
}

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

/// The Asset Preview panel's title, detail, hint and whether it renders.
pub type AssetPreviewContext = (String, String, String, bool);

/// A package's say over the Asset Preview panel.
pub struct AssetPreviewPanelProvider {
    pub package: &'static str,
    /// The panel's caption while the package's own preview is the one shown.
    pub context: fn(&EditorPanelSnapshot) -> Option<AssetPreviewContext>,
    /// Whether the panel renders `asset` by itself.
    pub renders: fn(&AssetEntry, bool) -> bool,
}

/// A package's view of an asset's structure in the Asset Structure panel.
pub struct AssetStructureProvider {
    pub package: &'static str,
    /// The structure of the selected asset, when the package shows it.
    pub panel: fn(&EditorPanelSnapshot) -> Option<AssetStructurePanel>,
    /// The inspector rows of the structure element `selected` names.
    pub inspector_rows: fn(&EditorPanelSnapshot, &str) -> Vec<InspectorRow>,
}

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
    Failed(Box<dyn std::error::Error + Send + Sync>),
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
    pub preview: for<'a> fn(&'a AssetPreviewSelection, &'a EditorPanelSnapshot) -> Option<PackageViewportPreview<'a>>,
}

/// The session code behind the pointer gestures a package's World View
/// extension finishes: its selections and edits.
pub struct ViewportGestureProvider {
    pub package: &'static str,
    /// Apply the gesture `payload` the extension described.
    pub apply: fn(&mut EditorSession, &serde_json::Value) -> EditorCommandResult,
}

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

/// The world transform of a 2D node, from its local transform and those of
/// its 2D ancestors, with the math of the package that owns 2D transforms.
pub struct WorldTransform2DProvider {
    pub package: &'static str,
    /// Compose `chain`, the local transforms root first and the node last;
    /// never empty.
    pub compose: fn(&[TransformData2D]) -> TransformData2D,
    /// The local transform that gives a node the world transform `world`
    /// under `parent`, the local transforms its new parent composes, root
    /// first; empty for none.
    pub localize: fn(parent: &[TransformData2D], world: &TransformData2D) -> TransformData2D,
}

/// The world transform of a 3D node, from its local transform and those of
/// its 3D ancestors, with the math of the package that owns 3D transforms.
pub struct WorldTransform3DProvider {
    pub package: &'static str,
    /// Compose `chain`, the local transforms root first and the node last;
    /// never empty.
    pub compose: fn(&[TransformData3D]) -> TransformData3D,
    /// The local transform that gives a node the world transform `world`
    /// under `parent`, the local transforms its new parent composes, root
    /// first; empty for none.
    pub localize: fn(parent: &[TransformData3D], world: &TransformData3D) -> TransformData3D,
}

/// An engine or editor data type a package owns that no project code declares,
/// with the fields a new asset of it starts with.
pub struct BuiltinDataSchemaProvider {
    pub package: &'static str,
    /// The `type` header of the type's `.acaciadata` files.
    pub type_header: &'static str,
    /// The C# class the editor shows the type by.
    pub name: &'static str,
    pub fields: fn() -> Vec<DataFieldDescriptor>,
}

/// The number of each kind of game a preset starts, or what is said of it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PresetCounts<T> {
    pub servers: T,
    pub clients: T,
    pub bots: T,
}

impl<T> PresetCounts<T> {
    pub(crate) fn map<U>(self, each: impl Fn(T) -> U) -> PresetCounts<U> {
        PresetCounts {
            servers: each(self.servers),
            clients: each(self.clients),
            bots: each(self.bots),
        }
    }

    pub(crate) fn zip_with<U, V>(self, other: PresetCounts<U>, each: impl Fn(T, U) -> V) -> PresetCounts<V> {
        PresetCounts {
            servers: each(self.servers, other.servers),
            clients: each(self.clients, other.clients),
            bots: each(self.bots, other.bots),
        }
    }
}

/// What a preset says of one of its numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PresetCount {
    /// The number until the user sets it.
    pub default: u16,
    /// The largest the user can set.
    pub limit: u16,
}

/// Makes the plan of a preset for the project at a folder, with a number of
/// each kind of game.
pub type MakePresetPlan = fn(&Path, PresetCounts<u16>) -> Result<PlayPlan, Box<dyn std::error::Error + Send + Sync>>;

/// A plan a package makes for a project that wrote none, from the numbers
/// the user sets in the editor.
pub struct PlayPreset {
    /// Play offers the plan only in projects that enable this package, or one
    /// that requires it.
    pub package: &'static str,
    /// The name of the plan. A plan of the project with the same name takes
    /// its place.
    pub name: &'static str,
    pub counts: PresetCounts<PresetCount>,
    /// No number it is given is above its limit.
    pub plan: MakePresetPlan,
}

fn by_package<T>(entries: &'static [T], package: fn(&T) -> &'static str) -> Vec<&'static T> {
    let mut sorted: Vec<&'static T> = entries.iter().collect();
    sorted.sort_by_key(|entry| package(entry));
    sorted
}

pub(crate) fn file_facts() -> Vec<&'static FileFactsProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<FileFactsProvider>(),
        |provider| provider.package,
    )
}

pub(crate) fn asset_kinds() -> Vec<&'static AssetKindProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<AssetKindProvider>(),
        |provider| provider.package,
    )
}

pub(crate) fn session_field(field_key: &str) -> Option<&'static SessionFieldProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<SessionFieldProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .find(|provider| field_key.starts_with(provider.prefix))
}

pub(crate) fn new_asset(kind: &str) -> Option<&'static NewAssetProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<NewAssetProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .find(|provider| provider.kind == kind)
}

/// The 2D world transform composer, when this build links one.
pub(crate) fn world_transform_2d() -> Option<&'static WorldTransform2DProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<WorldTransform2DProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .next()
}

/// The 3D world transform composer, when this build links one.
pub(crate) fn world_transform_3d() -> Option<&'static WorldTransform3DProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<WorldTransform3DProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .next()
}

/// The linked package data type whose files are headed `type_header`.
pub(crate) fn builtin_data_schema(type_header: &str) -> Option<&'static BuiltinDataSchemaProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<BuiltinDataSchemaProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .find(|provider| provider.type_header == type_header)
}

/// `package`'s scene preview, when this build links one.
pub fn scene_preview(package: &str) -> Option<&'static ScenePreviewProvider> {
    acacia_editor_protocol::editor_registry()
        .entries::<ScenePreviewProvider>()
        .iter()
        .find(|provider| provider.package == package)
}

pub(crate) fn asset_previews() -> Vec<&'static AssetPreviewPanelProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<AssetPreviewPanelProvider>(),
        |provider| provider.package,
    )
}

pub(crate) fn asset_structures() -> Vec<&'static AssetStructureProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<AssetStructureProvider>(),
        |provider| provider.package,
    )
}

/// The package previews of the selected asset, in package order.
pub fn viewport_previews<'a>(
    selection: &'a AssetPreviewSelection,
    snapshot: &'a EditorPanelSnapshot,
) -> impl Iterator<Item = PackageViewportPreview<'a>> + 'a {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<ViewportPreviewProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .filter_map(move |provider| (provider.preview)(selection, snapshot))
}

/// `package`'s viewport gesture code, when this build links one.
pub fn viewport_gesture(package: &str) -> Option<&'static ViewportGestureProvider> {
    acacia_editor_protocol::editor_registry()
        .entries::<ViewportGestureProvider>()
        .iter()
        .find(|provider| provider.package == package)
}

/// The decoder that previews the asset of `kind` at `path`, when this build
/// links one.
pub fn thumbnail_decoder(kind: &str, path: &str) -> Option<&'static ThumbnailDecoder> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<ThumbnailDecoder>(),
        |decoder| decoder.package,
    )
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
pub struct NewAssetTemplateProvider {
    pub package: &'static str,
    pub kind: &'static str,
    pub folder: &'static str,
    pub name: fn(&EditorSession, &str) -> Option<String>,
    pub create: fn(&mut EditorSession, &str, &str) -> (EditorCommandResult, Option<String>),
}
pub(crate) fn new_asset_template(kind: &str) -> Option<&'static NewAssetTemplateProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<NewAssetTemplateProvider>(),
        |provider| provider.package,
    )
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
pub(crate) fn asset_inspectors() -> Vec<&'static AssetInspectorProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<AssetInspectorProvider>(),
        |provider| provider.package,
    )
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
pub(crate) fn inspector_edit(row: &InspectorRow) -> Option<&'static InspectorEditProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<InspectorEditProvider>(),
        |provider| provider.package,
    )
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
    pub move_element: fn(&mut EditorSession, &str, &str, &str, crate::state::DropPosition) -> EditorCommandResult,
    pub rename_element: fn(&mut EditorSession, &str, &str, &str) -> EditorCommandResult,
    pub edit: for<'a> fn(&mut EditorSession, &str, AssetStructureAction<'a>) -> EditorCommandResult,
}
pub(crate) fn asset_structure_editing(panel: &AssetStructurePanel) -> Option<&'static AssetStructureEditingProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<AssetStructureEditingProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .find(|provider| panel.kind == crate::presentation::asset_structure::AssetStructureKind::Package(provider.kind))
}
pub struct InspectorActionProvider {
    pub package: &'static str,
    pub action: fn(&mut EditorSession, &InspectorRow, &str) -> Option<EditorCommandResult>,
}
pub struct AssetSourcePreviewProvider {
    pub package: &'static str,
    pub read: fn(&EditorPanelSnapshot, &AssetEntry) -> Option<String>,
}
pub struct AssetSourceProvider {
    pub package: &'static str,
    pub kind: &'static str,
    pub path: fn(&str) -> Option<String>,
}
pub fn asset_source_path(kind: &str, path: &str) -> Option<String> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<AssetSourceProvider>(),
        |provider| provider.package,
    )
    .into_iter()
    .filter(|provider| provider.kind == kind)
    .find_map(|provider| (provider.path)(path))
}

pub(crate) fn inspector_actions() -> Vec<&'static InspectorActionProvider> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<InspectorActionProvider>(),
        |provider| provider.package,
    )
}

pub(crate) fn session_lifecycle_hooks() -> Vec<&'static SessionLifecycleHooks> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<SessionLifecycleHooks>(),
        |hook| hook.package,
    )
}

pub(crate) fn play_presets() -> Vec<&'static PlayPreset> {
    by_package(
        acacia_editor_protocol::editor_registry().entries::<PlayPreset>(),
        |preset| preset.package,
    )
}

pub(crate) fn check_play_key(key: &str) -> Result<(), crate::session::PlayKeyError> {
    acacia_editor_protocol::editor_registry()
        .entries::<crate::session::PlayKeyCheck>()
        .iter()
        .try_for_each(|check| (check.0)(key))
}
