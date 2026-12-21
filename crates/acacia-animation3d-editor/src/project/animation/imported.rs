//! Who owns an imported clip's keys.
//!
//! An imported clip belongs to its source file: the editor only reads it and a
//! reimport replaces it. To change keys, an animator makes an editable copy, a
//! clip document the project owns, and from then on that copy is the source of
//! truth. Reimport never writes to it. The copy remembers the hash of the output
//! it came from, so the panel can say when the source moved on, and taking the
//! new keys is an explicit, undoable refresh that replaces the copy's own.
//! Whatever points at the imported clip keeps playing it until someone points it
//! at the copy.
//!
//! An overlay of adjustments merged at import was rejected: it needs a rule for
//! every key whose neighbours moved, and what plays would no longer be what any
//! one file says.

use std::collections::BTreeMap;

use acacia_animation3d::clip::{ANIMATION_CLIP_SCHEMA, AdditiveMode};
use acacia_animation3d::{BoneTransform, TagPayload};
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_curve::{Curve, CurveInterpolation};
use acacia_import::ProjectImportService;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value, value};

use super::super::read_clip_preview;
use super::{ANIMATION_CLIP_3D_DATA_TYPE, edit_animation_clip_document_journaled, parse_asset_id};
use crate::clip_preview::ClipPreviewPlayer;
use acacia_editor::project::{
    AssetFilesystemOperation, EditorProjectError, import_project_asset, normalize_asset_stem,
    open_project_dir_from_state, read_data_document, write_keys,
};
use acacia_editor::state::{AssetEntry, ClipSourceAction, ClipSourceView, EditorState};

const SOURCE_TABLE: &str = "source";
const SOURCE_ASSET: &str = "asset";
const SOURCE_HASH: &str = "output_sha256";

/// A number as its shortest decimal, so `0.1` stays `0.1` in the file.
fn decimal(number: f32) -> f64 {
    number.to_string().parse().unwrap_or(f64::from(number))
}

fn components(numbers: &[f32]) -> Value {
    let mut array = Array::new();
    for number in numbers {
        array.push(decimal(*number));
    }
    Value::Array(array)
}

/// One curve's keys, read across every segment of a streamed clip.
#[derive(Default)]
struct CurveKeys {
    keys: Vec<(f64, Value)>,
    interpolation: Option<CurveInterpolation>,
}

impl CurveKeys {
    fn append<T: Clone>(&mut self, curve: &Curve<T>, read: impl Fn(T) -> Value) {
        if curve.is_empty() {
            return;
        }
        self.interpolation.get_or_insert(curve.interpolation);
        for key in curve.keyframes() {
            // Neighbouring segments share their boundary key.
            let time = decimal(key.time);
            if self.keys.last().is_none_or(|(last, _)| *last < time) {
                self.keys.push((time, read(key.value)));
            }
        }
    }

    /// The curve as a document table. A runtime curve with no keys plays
    /// `held`; a document curve must have a key, so it holds that value in one.
    fn table(mut self, held: Option<Value>) -> Option<Table> {
        if self.keys.is_empty() {
            self.keys.push((0.0, held?));
        }
        let mut table = Table::new();
        table["interpolation"] = value(format!(
            "{:?}",
            self.interpolation.unwrap_or(CurveInterpolation::Linear)
        ));
        write_keys(&mut table, &self.keys);
        Some(table)
    }
}

#[derive(Default)]
struct BoneKeys {
    translations: CurveKeys,
    rotations: CurveKeys,
    scales: CurveKeys,
}

fn bone_table(bone: u16, keys: BoneKeys, rest: Option<&BoneTransform>) -> Result<Table, String> {
    let missing =
        || format!("Bone {bone} has a curve with no keys, and the clip has no skeleton to give its rest pose.");
    let translation = rest.map(|rest| components(&rest.translation.to_array()));
    let rotation = rest.map(|rest| components(&rest.rotation.to_array()));
    let scale = rest.map(|rest| components(&rest.scale.to_array()));
    let mut table = Table::new();
    table["bone_index"] = value(i64::from(bone));
    table["translations"] = Item::Table(keys.translations.table(translation).ok_or_else(missing)?);
    table["rotations"] = Item::Table(keys.rotations.table(rotation).ok_or_else(missing)?);
    table["scales"] = Item::Table(keys.scales.table(scale).ok_or_else(missing)?);
    Ok(table)
}

/// The document a copy of `player`'s clip holds. A compressed clip's keys are
/// what its compression kept, and the copy stores them uncompressed and whole:
/// compression and streaming settings are the project's to choose again.
fn clip_document(player: &ClipPreviewPlayer, source: &str, output_sha256: &str) -> Result<DocumentMut, String> {
    let clip = player.clip();
    if !matches!(acacia_animation3d::engine::clip_additive(clip), AdditiveMode::Normal) {
        return Err(
            "A clip document cannot hold an additive clip's reference pose, so this clip cannot be copied.".to_owned(),
        );
    }
    let mut document = DocumentMut::new();
    document["type"] = value(ANIMATION_CLIP_3D_DATA_TYPE);
    document["schema"] = value(ANIMATION_CLIP_SCHEMA);
    document["duration"] = value(decimal(clip.duration()));
    document["sample_rate"] = value(decimal(clip.sample_rate()));
    document["loop_mode"] = value(format!("{:?}", acacia_animation3d::engine::clip_loop_mode(clip)));
    let skeleton_id = acacia_animation3d::engine::clip_skeleton_id(clip);
    if skeleton_id != AssetId::NIL {
        document["skeleton"] = value(skeleton_id.to_string());
    }
    let mut provenance = Table::new();
    provenance[SOURCE_ASSET] = value(source);
    provenance[SOURCE_HASH] = value(output_sha256);
    document[SOURCE_TABLE] = Item::Table(provenance);

    let mut bones: BTreeMap<u16, BoneKeys> = BTreeMap::new();
    let mut morphs: BTreeMap<String, CurveKeys> = BTreeMap::new();
    for tracks in player.tracks() {
        for track in &tracks.bones {
            let keys = bones.entry(track.bone_index).or_default();
            keys.translations
                .append(&track.translations, |key| components(&key.to_array()));
            keys.rotations
                .append(&track.rotations, |key| components(&key.to_array()));
            keys.scales.append(&track.scales, |key| components(&key.to_array()));
        }
        for track in &tracks.morphs {
            morphs
                .entry(track.target_name.clone())
                .or_default()
                .append(&track.weights, |key| Value::from(decimal(key)));
        }
    }
    if !bones.is_empty() {
        let mut tracks = ArrayOfTables::new();
        for (bone, keys) in bones {
            let rest = player
                .skeleton()
                .and_then(|skeleton| acacia_animation3d::engine::skeleton_rest_pose(skeleton).get(usize::from(bone)));
            tracks.push(bone_table(bone, keys, rest)?);
        }
        document["tracks"] = Item::ArrayOfTables(tracks);
    }
    let morphs: Vec<Table> = morphs
        .into_iter()
        .filter_map(|(name, keys)| {
            let mut table = Table::new();
            table["target_name"] = value(name);
            table["weights"] = Item::Table(keys.table(None)?);
            Some(table)
        })
        .collect();
    if !morphs.is_empty() {
        document["morph_tracks"] = Item::ArrayOfTables(morphs.into_iter().collect());
    }
    if let Some(root) = acacia_animation3d::engine::clip_root_motion(clip) {
        let mut translations = CurveKeys::default();
        translations.append(&root.translations, |key| components(&key.to_array()));
        let mut rotations = CurveKeys::default();
        rotations.append(&root.rotations, |key| components(&key.to_array()));
        let mut table = Table::new();
        table["translations"] = translations
            .table(Some(components(&[0.0; 3])))
            .map_or(Item::None, Item::Table);
        table["rotations"] = rotations
            .table(Some(components(&[0.0, 0.0, 0.0, 1.0])))
            .map_or(Item::None, Item::Table);
        document["root_motion"] = Item::Table(table);
    }
    let clip_tags = acacia_animation3d::engine::clip_tags(clip);
    if !clip_tags.is_empty() {
        let mut tags = ArrayOfTables::new();
        for tag in clip_tags {
            let mut table = Table::new();
            table["name"] = value(tag.name.as_str());
            table["start_time"] = value(decimal(acacia_animation3d::engine::animation_tag_start_time(tag)));
            table["end_time"] = value(decimal(acacia_animation3d::engine::animation_tag_end_time(tag)));
            if let Some(payload) = tag_payload(acacia_animation3d::engine::animation_tag_payload(tag))? {
                table["payload"] = payload;
            }
            tags.push(table);
        }
        document["tags"] = Item::ArrayOfTables(tags);
    }
    let sync_markers = acacia_animation3d::engine::clip_sync_markers(clip);
    if !sync_markers.is_empty() {
        let mut markers = ArrayOfTables::new();
        for marker in sync_markers {
            let mut table = Table::new();
            table["name"] = value(marker.name.as_str());
            table["time"] = value(decimal(marker.time));
            markers.push(table);
        }
        document["sync_markers"] = Item::ArrayOfTables(markers);
    }
    Ok(document)
}

/// A tag's payload as its document table. The importer reads no key as none.
fn tag_payload(payload: &TagPayload) -> Result<Option<Item>, String> {
    #[derive(serde::Serialize)]
    struct Tag<'a> {
        payload: &'a TagPayload,
    }
    if matches!(payload, TagPayload::None) {
        return Ok(None);
    }
    let text = toml::to_string(&Tag { payload }).map_err(|error| error.to_string())?;
    let mut document: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| error.to_string())?;
    Ok(document.remove("payload"))
}

fn invalid(message: impl Into<String>) -> EditorProjectError {
    EditorProjectError::InvalidAnimationClipEdit(message.into())
}

/// The hash of what the project last imported for `clip`.
fn output_hash(state: &EditorState, target: &ImportTarget, clip: AssetId) -> Option<String> {
    let store = ProjectImportStore::open(state.project_path()).ok()?;
    let output = store.manifest(target)?.output(clip)?;
    Some(output.object_sha256.to_string())
}

fn source_document(
    service: &ProjectImportService,
    state: &EditorState,
    source: AssetId,
) -> Result<DocumentMut, EditorProjectError> {
    let target = service.target();
    let player = read_clip_preview(state, target, source, None).map_err(invalid)?;
    let hash =
        output_hash(state, target, source).ok_or_else(|| invalid(format!("Clip {source} has no imported output.")))?;
    clip_document(&player, &source.to_string(), &hash).map_err(invalid)
}

/// What to call a clip: `assets/hero.gltf#animations/0.acaciadata` is `hero_0`,
/// and a file holding only the clip goes by its own name.
fn clip_title(asset: &AssetEntry) -> String {
    let stem = |path: &str| {
        let stem = std::path::Path::new(path).file_stem();
        let stem = stem.and_then(std::ffi::OsStr::to_str);
        stem.unwrap_or(path).to_owned()
    };
    match asset.path.split_once('#') {
        Some((file, part)) => format!("{}_{}", stem(file), stem(part)),
        None => stem(&asset.path),
    }
}

/// Copy the imported clip `asset_id` to a clip document the project owns.
/// Returns the copy. Like every newly created clip it is not an undo step.
pub(crate) fn make_editable_clip_copy(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetId, EditorProjectError> {
    let source = parse_asset_id(asset_id)?;
    let asset = state
        .assets()
        .iter()
        .find(|asset| asset.id == asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let stem: String = clip_title(asset)
        .chars()
        .map(|c| match c.is_alphanumeric() || c == '-' {
            true => c,
            false => '_',
        })
        .collect();
    let stem = normalize_asset_stem(&format!("{stem}_edit"))?;
    let document = source_document(service, state, source)?;
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = format!("assets/animations/{stem}.acaciadata");
    let path = project_dir.join(&relative_path);
    if path.exists() {
        return Err(EditorProjectError::AssetPathExists(path.display().to_string()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, document.to_string())?;
    import_project_asset(service, state, &relative_path, false).inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })
}

/// The clip the document of `asset` was copied from.
fn copied_from(state: &EditorState, asset: &AssetEntry) -> Option<(String, String)> {
    let project_dir = open_project_dir_from_state(state).ok()?;
    let (_, table) = read_data_document(&project_dir, &asset.path)?;
    let source = table.get(SOURCE_TABLE)?.as_table()?;
    let text = |key: &str| Some(source.get(key)?.as_str()?.to_owned());
    Some((text(SOURCE_ASSET)?, text(SOURCE_HASH)?))
}

/// Replace the keys of the copy `asset_id` with what its source holds now.
pub(crate) fn refresh_clip_from_source(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let asset = state
        .assets()
        .iter()
        .find(|asset| asset.id == asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let (source, _) = copied_from(state, asset).ok_or_else(|| invalid("This clip was not copied from another."))?;
    let source = parse_asset_id(&source)?;
    let refreshed = source_document(service, state, source)?;
    edit_animation_clip_document_journaled(
        service,
        state,
        asset_id,
        ANIMATION_CLIP_3D_DATA_TYPE,
        format!("Refresh animation clip {asset_id} from its source"),
        true,
        move |document| {
            *document = refreshed;
            Ok(())
        },
    )
}

/// What the selected 3D clip's keys answer to, when something other than its
/// own document. Read on every publish: a source can change under an open panel.
pub(crate) fn selected_clip_source(state: &EditorState, target: &ImportTarget) -> Option<ClipSourceView> {
    let asset = state
        .selected_asset()
        .filter(|asset| asset.kind == ANIMATION_CLIP_3D_DATA_TYPE)?;
    if !asset.path.split('#').next()?.ends_with(".acaciadata") {
        let file = asset.path.split('#').next()?;
        return Some(ClipSourceView {
            status: format!("Imported from {file}; a reimport replaces these keys."),
            action: ClipSourceAction::MakeEditableCopy,
        });
    }
    let (source, copied_hash) = copied_from(state, asset)?;
    let name = state.assets().iter().find(|entry| entry.id == source).map(clip_title);
    let current = source.parse().ok().and_then(|id| output_hash(state, target, id));
    Some(match (name, current) {
        (Some(name), Some(hash)) if hash != copied_hash => ClipSourceView {
            status: format!("{name} changed since this copy; these keys stay until refreshed."),
            action: ClipSourceAction::RefreshFromSource,
        },
        (Some(name), Some(_)) => ClipSourceView {
            status: format!("Editable copy of {name}, unchanged since."),
            action: ClipSourceAction::None,
        },
        _ => ClipSourceView {
            status: "The clip this was copied from is gone; these keys stay.".to_owned(),
            action: ClipSourceAction::None,
        },
    })
}
