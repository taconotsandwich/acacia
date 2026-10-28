use acacia_editor::session::EditorSession;
use acacia_light3d::LightingBakeProfile;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;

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
    pub fn saved(session: &EditorSession) -> Result<Self, String> {
        if session.play_session_state().is_active() {
            return Err("Exit play mode before baking lighting.".into());
        }
        if session.has_unsaved_world_changes() {
            return Err("Save the world before baking lighting.".into());
        }
        let relative = session
            .world_document_path()
            .ok_or("Open and save a world before baking lighting.")?;
        let project = Path::new(session.project_path())
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let scene = project
            .join(relative)
            .canonicalize()
            .map_err(|_| "Save the world before baking lighting.")?;
        let assets = project
            .join("assets")
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !scene.starts_with(assets) {
            return Err("The saved world must be inside the project's assets folder.".into());
        }
        let source = std::fs::read(&scene).map_err(|error| error.to_string())?;
        let file = acacia_node::parse_node_file(
            std::str::from_utf8(&source).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let id = session
            .world_document_uuid()
            .ok_or("Save the world before baking lighting.")?;
        if file.header.id != id {
            return Err("Save the current world before baking lighting.".into());
        }
        let modified = std::fs::metadata(&scene)
            .and_then(|metadata| metadata.modified())
            .ok();
        let generation = acacia_asset::ProjectImportStore::open(&project)
            .map_err(|error| error.to_string())?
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
                metadata.len() == self.source.len() as u64
                    && metadata.modified().ok() == self.modified
            })
    }

    pub fn source_unchanged(&self) -> bool {
        std::fs::read(&self.scene).is_ok_and(|source| source == self.source)
            && acacia_asset::ProjectImportStore::open(&self.project)
                .is_ok_and(|store| store.generation_sha256() == self.generation.as_ref())
    }

    pub fn profile(&self, path: Option<&str>) -> Result<LightingBakeProfile, String> {
        let Some(path) = path else {
            return Ok(LightingBakeProfile::default());
        };
        acacia_asset::AssetKey::project(path).map_err(|error| error.to_string())?;
        let file = self
            .project
            .join(path)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if !file.starts_with(self.project.join("assets"))
            || file
                .extension()
                .is_none_or(|extension| extension != "acaciadata")
        {
            return Err("Choose a LightingBakeProfile data asset inside assets.".into());
        }
        let source = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
        acacia_lightbake::parse_lighting_bake_profile(&source)
    }
}
