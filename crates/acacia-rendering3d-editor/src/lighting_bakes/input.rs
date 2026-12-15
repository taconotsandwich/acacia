use acacia_editor::session::EditorSession;
use acacia_light3d::LightingBakeProfile;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;

/// Failure snapshotting a saved world or loading a lighting bake profile.
#[derive(Debug)]
pub enum LightingBakeInputError {
    PlayModeActive,
    UnsavedWorldChanges,
    NoOpenWorld,
    WorldNotSaved,
    WorldOutsideAssets,
    WorldIdMismatch,
    InvalidProfilePath,
    Io(std::io::Error),
    InvalidUtf8(std::str::Utf8Error),
    NodeFile(Box<acacia_node::NodeError>),
    ImportStore(Box<acacia_asset::AssetRegistryError>),
    AssetUri(acacia_asset::AssetUriError),
    ParseProfile(acacia_lightbake::LightingBakeProfileError),
}

impl fmt::Display for LightingBakeInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlayModeActive => write!(f, "Exit play mode before baking lighting."),
            Self::UnsavedWorldChanges | Self::WorldNotSaved => {
                write!(f, "Save the world before baking lighting.")
            }
            Self::NoOpenWorld => write!(f, "Open and save a world before baking lighting."),
            Self::WorldOutsideAssets => write!(f, "The saved world must be inside the project's assets folder."),
            Self::WorldIdMismatch => write!(f, "Save the current world before baking lighting."),
            Self::InvalidProfilePath => write!(f, "Choose a LightingBakeProfileAsset data asset inside assets."),
            Self::Io(source) => write!(f, "{source}"),
            Self::InvalidUtf8(source) => write!(f, "{source}"),
            Self::NodeFile(source) => write!(f, "{source}"),
            Self::ImportStore(source) => write!(f, "{source}"),
            Self::AssetUri(source) => write!(f, "{source}"),
            Self::ParseProfile(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for LightingBakeInputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            Self::InvalidUtf8(source) => Some(source),
            Self::NodeFile(source) => Some(source.as_ref()),
            Self::ImportStore(source) => Some(source.as_ref()),
            Self::AssetUri(source) => Some(source),
            Self::ParseProfile(source) => Some(source),
            Self::PlayModeActive
            | Self::UnsavedWorldChanges
            | Self::NoOpenWorld
            | Self::WorldNotSaved
            | Self::WorldOutsideAssets
            | Self::WorldIdMismatch
            | Self::InvalidProfilePath => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Input {
    pub project: PathBuf,
    project_token: String,
    pub scene: PathBuf,
    relative_scene: String,
    id: Uuid,
    source: Vec<u8>,
    modified: Option<SystemTime>,
    generation: Option<acacia_asset::Sha256Digest>,
}

impl Input {
    pub fn saved(session: &EditorSession) -> Result<Self, LightingBakeInputError> {
        if session.play_session_state().is_active() {
            return Err(LightingBakeInputError::PlayModeActive);
        }
        if session.has_unsaved_world_changes() {
            return Err(LightingBakeInputError::UnsavedWorldChanges);
        }
        let relative = session
            .world_document_path()
            .ok_or(LightingBakeInputError::NoOpenWorld)?;
        let project = Path::new(session.project_path())
            .canonicalize()
            .map_err(LightingBakeInputError::Io)?;
        let scene = project
            .join(relative)
            .canonicalize()
            .map_err(|_| LightingBakeInputError::WorldNotSaved)?;
        let assets = project
            .join("assets")
            .canonicalize()
            .map_err(LightingBakeInputError::Io)?;
        if !scene.starts_with(assets) {
            return Err(LightingBakeInputError::WorldOutsideAssets);
        }
        let source = std::fs::read(&scene).map_err(LightingBakeInputError::Io)?;
        let text = std::str::from_utf8(&source).map_err(LightingBakeInputError::InvalidUtf8)?;
        let file =
            acacia_node::parse_node_file(text).map_err(|error| LightingBakeInputError::NodeFile(Box::new(error)))?;
        let id = session
            .world_document_uuid()
            .ok_or(LightingBakeInputError::WorldNotSaved)?;
        if file.header.id != id {
            return Err(LightingBakeInputError::WorldIdMismatch);
        }
        let modified = std::fs::metadata(&scene).and_then(|metadata| metadata.modified()).ok();
        let generation = acacia_asset::ProjectImportStore::open(&project)
            .map_err(|error| LightingBakeInputError::ImportStore(Box::new(error)))?
            .generation_sha256()
            .cloned();
        Ok(Self {
            project,
            project_token: session.project_path().to_string(),
            generation,
            scene,
            relative_scene: relative.to_string(),
            id,
            source,
            modified,
        })
    }

    pub fn same_project(&self, session: &EditorSession) -> bool {
        session.project_path() == self.project_token
    }

    pub fn current(&self, session: &EditorSession) -> bool {
        self.same_project(session)
            && session.world_document_path() == Some(self.relative_scene.as_str())
            && session.world_document_uuid() == Some(self.id)
            && !session.has_unsaved_world_changes()
            && std::fs::metadata(&self.scene).is_ok_and(|metadata| {
                metadata.len() == self.source.len() as u64 && metadata.modified().ok() == self.modified
            })
    }

    pub fn source_unchanged(&self) -> bool {
        std::fs::read(&self.scene).is_ok_and(|source| source == self.source)
            && acacia_asset::ProjectImportStore::open(&self.project)
                .is_ok_and(|store| store.generation_sha256() == self.generation.as_ref())
    }

    pub fn profile(&self, path: Option<&str>) -> Result<LightingBakeProfile, LightingBakeInputError> {
        let Some(path) = path else {
            return Ok(LightingBakeProfile::default());
        };
        acacia_asset::AssetKey::project(path).map_err(LightingBakeInputError::AssetUri)?;
        let file = self
            .project
            .join(path)
            .canonicalize()
            .map_err(LightingBakeInputError::Io)?;
        if !file.starts_with(self.project.join("assets"))
            || file.extension().is_none_or(|extension| extension != "acaciadata")
        {
            return Err(LightingBakeInputError::InvalidProfilePath);
        }
        let source = std::fs::read_to_string(file).map_err(LightingBakeInputError::Io)?;
        acacia_lightbake::parse_lighting_bake_profile(&source).map_err(LightingBakeInputError::ParseProfile)
    }
}
