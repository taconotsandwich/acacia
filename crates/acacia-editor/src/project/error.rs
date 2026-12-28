#[derive(Debug, thiserror::Error)]
pub enum EditorProjectError {
    #[error("project path is empty")]
    EmptyPath,

    #[error("project path '{0}' must be a folder or <project-name>.acaprj")]
    InvalidPath(String),

    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Ignore(#[from] acacia_project::ignore::IgnoreError),

    #[error(transparent)]
    Project(#[from] acacia_project::scaffold::ProjectError),

    #[error(transparent)]
    EntryProject(#[from] acacia_project::scaffold::EntryProjectError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    AssetRegistry(#[from] acacia_asset::error::AssetRegistryError),

    #[error(transparent)]
    Import(#[from] acacia_import::ImportFailure),

    #[error("managed importers: {0}")]
    ManagedImporters(String),

    #[error(transparent)]
    State(#[from] crate::state::EditorStateError),

    #[error(transparent)]
    EditorLock(#[from] acacia_editor_protocol::editor_lock::EditorLockError),

    #[error("no project is open")]
    NoOpenProject,

    #[error("project has no editable startup world")]
    NoStartupWorld,

    #[error("Save the world under assets before creating tile data.")]
    TileDataNeedsSavedWorld,

    #[error("project-relative path '{0}' must stay inside the project")]
    InvalidProjectRelativePath(String),

    #[error("asset id '{0}' was not found")]
    AssetNotFound(String),

    #[error("asset path is empty")]
    EmptyAssetPath,

    #[error("asset path '{0}' must stay inside the project")]
    InvalidAssetPath(String),

    #[error("asset path '{0}' lies inside a native script crate")]
    SourceInScriptCrate(String),

    #[error("asset path already exists: {0}")]
    AssetPathExists(String),

    #[error("the edit is not applied: {0}")]
    AssetEditNotApplied(#[from] super::UnappliedAssetEdit),

    #[error("invalid script name '{0}'")]
    InvalidScriptName(String),

    #[error("unsupported primitive shape '{0}' (expected cube, sphere, plane, or capsule)")]
    UnsupportedPrimitive(String),

    #[error("engine package '{0}' is not enabled")]
    EnginePackageDisabled(&'static str),

    #[error("invalid asset name '{0}'")]
    InvalidAssetName(String),

    #[error("asset '{0}' is not an editable material")]
    NotEditableMaterial(String),

    #[error("asset '{0}' is not an editable data asset; run Build Scripts to harvest its schema")]
    NotEditableDataAsset(String),

    #[error("data asset '{0}' is missing its type header")]
    InvalidDataAssetTypeHeader(String),

    #[error("asset '{0}' is not an editable animation clip")]
    NotEditableAnimationClip(String),

    #[error("unknown data type '{0}'; run Build Scripts to harvest its schema")]
    UnknownDataType(String),

    #[error("'{data_type}' assets are authored in the {editor} editor, not the Inspector")]
    PackageEditorDataType { data_type: String, editor: &'static str },

    #[error("unknown data field '{field}' for data type '{data_type}'")]
    UnknownDataField { data_type: String, field: String },

    #[error("invalid value for data field '{field}': {message}")]
    InvalidDataFieldValue { field: String, message: String },

    #[error("asset '{0}' has no editable fields")]
    NotEditableAsset(String),

    #[error("'{0}' changed outside the editor since the editor read it, so it is left alone")]
    ExternalAssetChange(String),

    #[error("the source of '{asset}' cannot be edited: {message}")]
    InvalidAssetSource { asset: String, message: String },

    #[error("asset '{0}' is not an editable input action map asset")]
    NotEditableInputAsset(String),

    #[error("asset '{0}' is not an editable node asset")]
    NotEditableNodeAsset(String),

    #[error("unknown node asset field '{field}'")]
    UnknownNodeAssetField { field: String },

    #[error("invalid value for node asset field '{field}': {message}")]
    InvalidNodeAssetFieldValue { field: String, message: String },

    #[error("unknown material field '{field}' for material type '{material_type}'")]
    UnknownMaterialField { material_type: String, field: String },

    #[error("invalid value for material field '{field}': {message}")]
    InvalidMaterialFieldValue { field: String, message: String },

    #[error("unknown importer setting '{path}' for importer '{importer_id}'")]
    UnknownImporterSetting { importer_id: String, path: String },

    #[error("invalid value for importer setting '{path}': {message}")]
    InvalidImporterSettingValue { path: String, message: String },

    #[error("unknown timeline field '{0}'")]
    UnknownTimelineField(String),

    #[error("invalid value for timeline field '{field}': {message}")]
    InvalidTimelineFieldValue { field: String, message: String },

    #[error("timeline track '{track}' not found in asset '{asset}'")]
    TimelineTrackNotFound { asset: String, track: String },

    #[error("timeline clip '{clip}' not found on track '{track}' in asset '{asset}'")]
    TimelineClipNotFound { asset: String, track: String, clip: String },

    #[error("invalid timeline edit: {0}")]
    InvalidTimelineEdit(String),

    #[error("invalid tween edit: {0}")]
    InvalidTweenEdit(String),

    #[error("invalid animation clip edit: {0}")]
    InvalidAnimationClipEdit(String),

    #[error("invalid input rename: {0}")]
    InvalidInputRename(String),

    #[error("setting field key '{0}' is not '<category>/<field>'")]
    InvalidSettingFieldKey(String),

    #[error("unknown settings category '{0}'")]
    UnknownSettingsCategory(String),

    #[error("unknown settings field '{field}' for category '{category}'")]
    UnknownSettingsField { category: String, field: String },

    #[error("invalid value for settings field '{field}': {message}")]
    InvalidSettingsFieldValue { field: String, message: String },

    #[error("user settings '{0}' cannot be saved without a user settings directory")]
    UserSettingsUnavailable(String),

    #[error("script file already exists: {0}")]
    ScriptExists(String),

    #[error("Acacia.Engine.dll was not found; set ACACIA_ENGINE_DIR or build dotnet/Acacia/Engine")]
    EnginePathsUnavailable,

    #[error("this install has no managed engine at {0}; rebuild the bundle")]
    BundledEngineMissing(String),

    #[error("ACACIA_ENGINE_DIR names {0}, which holds no editor build of Acacia.Engine.dll")]
    EngineDirMissingEngine(String),

    #[error(transparent)]
    Paths(#[from] acacia_paths::AcaciaPathError),

    #[error("dotnet build failed: {0}")]
    DotnetBuildFailed(String),

    #[error("Rust script build failed: {0}")]
    RustScriptBuildFailed(String),

    #[error("Acacia.SourceGenerator build failed: {0}")]
    SourceGeneratorBuildFailed(String),

    #[error("Acacia.Engine editor build failed: {0}")]
    EngineBuildFailed(String),

    #[error("Acacia.Weaver build failed: {0}")]
    WeaverBuildFailed(String),

    #[error("the server build failed: {0}")]
    ServerBuildFailed(Box<EditorProjectError>),

    #[error("script build was cancelled")]
    BuildCancelled,

    #[error("Acacia.Weaver metadata extraction failed: {0}")]
    ScriptMetadataFailed(String),

    #[error("Acacia.Weaver metadata tool was not found: {0}")]
    WeaverUnavailable(String),

    #[error("package script build graph is invalid: {0}")]
    PackageScriptsInvalid(String),

    #[error("package refresh recovery failed: {0}")]
    PackageRefreshRecovery(String),

    #[error("compiled script manifest was not found: {0}")]
    BehaviorManifestUnavailable(String),

    #[error("compiled script manifest is invalid: {0}")]
    BehaviorManifestInvalid(String),

    #[error("failed to run dotnet build: {0}")]
    DotnetUnavailable(String),

    #[error("failed to encode asset: {0}")]
    AssetEncodeFailed(String),

    #[error("I/O error: {0}")]
    IO(#[from] std::io::Error),
}

impl From<acacia_paths::project_relative::ProjectRelativePathError> for EditorProjectError {
    fn from(error: acacia_paths::project_relative::ProjectRelativePathError) -> Self {
        use acacia_paths::project_relative::ProjectRelativePathError;
        match error {
            ProjectRelativePathError::NotRelative(path) | ProjectRelativePathError::OutsideProject(path) => {
                Self::InvalidProjectRelativePath(path)
            }
            ProjectRelativePathError::Resolve { source, .. } => Self::IO(source),
        }
    }
}
