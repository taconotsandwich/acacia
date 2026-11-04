use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_animation3d::clip::ClipTrackStorage;
use acacia_animation3d::clip::streaming::ClipSegment;
use acacia_animation3d::clip_source::ClipSource;
use acacia_animation3d::montage::{
    BlendCurve, BlendParams, MontageDescriptor, MontageInterruption, MontageSectionDescriptor,
};
use acacia_animation3d::{AnimationClip3D, RetargetMap, Skeleton};
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_import::ProjectImportService;
use acacia_loader::{AssetServer, DevelopmentCatalog};

use crate::montage_authoring::{
    MontageAuthoringError, MontageDocument, MontagePlayer, preview_server,
};
use crate::state::EditorState;

use super::asset_document::AssetDocument;
use super::paths::{normalize_asset_stem, open_project_dir_from_state, resolve_asset_source_file};
use super::retarget::read_imported_bytes;
use super::{AssetFilesystemOperation, EditorProjectError, import_project_asset};

const DEFAULT_SLOT: &str = "default";
const FIRST_SECTION: &str = "Main";
const DEFAULT_BLEND: BlendParams = BlendParams {
    duration: 0.2,
    curve: BlendCurve::Linear,
};

pub(crate) fn open_montage_source(
    state: &EditorState,
    asset_id: AssetId,
) -> Result<(PathBuf, MontageDocument), MontageAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
    let entry = store
        .registry()
        .lookup(asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let path = editable_source_path(&project_dir, entry.path())?;
    let document = MontageDocument::parse(&std::fs::read(&path)?)?;
    Ok((path, document))
}

fn editable_source_path(project: &Path, source: &str) -> Result<PathBuf, MontageAuthoringError> {
    if source.contains('#')
        || Path::new(source).extension().and_then(|ext| ext.to_str()) != Some("acaciadata")
    {
        return Err(MontageAuthoringError::Source(
            "only authored .acaciadata montages are editable".into(),
        ));
    }
    resolve_asset_source_file(project, source)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source.into()).into())
}

/// A new montage plays all of one imported clip once.
pub(crate) fn create_montage_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    clip: AssetId,
) -> Result<AssetId, MontageAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/animations/{stem}.acaciadata");
    let path = project_dir.join(&relative_path);
    if path.exists() {
        let path = path.display().to_string();
        return Err(EditorProjectError::AssetPathExists(path).into());
    }
    let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
    let imported: AnimationClip3D = read_imported(&store, service.target(), clip)?;
    let document = MontageDocument::new(MontageDescriptor {
        slot: DEFAULT_SLOT.into(),
        root_motion: false,
        blend_in: DEFAULT_BLEND,
        blend_out: DEFAULT_BLEND,
        blend_out_trigger: 0.0,
        interruption: MontageInterruption::default(),
        sections: vec![MontageSectionDescriptor {
            name: FIRST_SECTION.into(),
            clip: ClipSource {
                clip_id: clip,
                retarget_map: None,
            },
            clip_start: 0.0,
            clip_end: imported.duration,
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    })?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, document.source_bytes())?;
    import_project_asset(service, state, &relative_path, false).map_err(|error| {
        let _ = std::fs::remove_file(&path);
        error.into()
    })
}

/// Compile a draft against the imported clips and load what it plays, so what
/// previews is what applies. All of it comes from one committed generation.
pub(crate) fn read_montage_player(
    project: &Path,
    target: &ImportTarget,
    document: &MontageDocument,
) -> Result<MontagePlayer, MontageAuthoringError> {
    document.descriptor().validate()?;
    let store = ProjectImportStore::open(project).map_err(EditorProjectError::from)?;
    let mut server = preview_server();
    let mut clips = HashMap::new();
    let mut skeleton_id = None;
    for section in &document.descriptor().sections {
        let source = section.clip;
        let bound_to = |error: MontageAuthoringError| {
            MontageAuthoringError::Source(format!("section {:?}: {error}", section.name))
        };
        let clip: AnimationClip3D =
            read_imported(&store, target, source.clip_id).map_err(bound_to)?;
        if let ClipTrackStorage::Segmented(index) = &clip.tracks {
            for segment in index.segments() {
                load::<ClipSegment>(&mut server, &store, target, segment.id).map_err(bound_to)?;
            }
        }
        load::<AnimationClip3D>(&mut server, &store, target, source.clip_id).map_err(bound_to)?;
        let target_skeleton = match source.retarget_map {
            Some(map_id) => {
                let map: RetargetMap = read_imported(&store, target, map_id).map_err(bound_to)?;
                for skeleton in [map.source_skeleton(), map.target_skeleton()] {
                    load::<Skeleton>(&mut server, &store, target, skeleton).map_err(bound_to)?;
                }
                load::<RetargetMap>(&mut server, &store, target, map_id).map_err(bound_to)?;
                map.target_skeleton()
            }
            None => clip.skeleton_id,
        };
        if *skeleton_id.get_or_insert(target_skeleton) != target_skeleton {
            return Err(MontageAuthoringError::Source(format!(
                "section {:?} plays on a different skeleton than the sections before it",
                section.name
            )));
        }
        clips.insert(source.clip_id, clip.duration);
    }
    let montage = document.compile(|source| clips.get(&source.clip_id).copied())?;
    let skeleton_id = skeleton_id.expect("a validated montage has a section");
    let skeleton: Skeleton = read_imported(&store, target, skeleton_id)?;
    MontagePlayer::new(server, montage, skeleton_id, skeleton)
}

fn read_imported<T: Asset + serde::de::DeserializeOwned>(
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<T, MontageAuthoringError> {
    let bytes = read_imported_bytes::<T, _>(store, target, id, MontageAuthoringError::Source)?;
    acacia_animation3d::asset_codec::decode(&bytes).map_err(|error| {
        MontageAuthoringError::Source(format!("cannot decode asset {id}: {error}"))
    })
}

/// The server finds what an asset depends on through its catalogs, so each asset
/// gets an entry here even though its bytes come straight from the store.
fn load<T: Asset>(
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
) -> Result<(), MontageAuthoringError> {
    if server.get_handle::<T>(id).is_none() {
        let bytes = read_imported_bytes::<T, _>(store, target, id, MontageAuthoringError::Source)?;
        let mut catalog = DevelopmentCatalog::new();
        catalog.register(id, T::TYPE_NAME, "project-import", None);
        server.add_catalog(catalog);
        server.load_from_bytes::<T>(id, &bytes);
        server.process_dependencies();
    }
    Ok(())
}

/// Journaled like any asset edit, and refused if the source moved on from the
/// revision the draft was made against.
pub(crate) fn commit_montage_edit(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: AssetId,
    expected_path: &Path,
    saved_bytes: &[u8],
    candidate: &MontageDocument,
) -> Result<AssetFilesystemOperation, MontageAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    read_montage_player(&project_dir, service.target(), candidate)?;
    let text = std::str::from_utf8(candidate.source_bytes())
        .map_err(|error| MontageAuthoringError::Source(error.to_string()))?
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| MontageAuthoringError::Source(error.to_string()))?;
    let document = AssetDocument::open(state, &asset_id.to_string())?;
    if document.source_file != expected_path {
        return Err(MontageAuthoringError::ExternalSourceChange);
    }
    let stem = expected_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| asset_id.to_string());
    let saved = acacia_asset::hash_bytes(saved_bytes);
    let operation = document.edit(
        service,
        state,
        format!("Edit montage {stem}"),
        Some(&saved),
        |source| {
            *source = text;
            Ok(())
        },
    )?;
    Ok(operation)
}
