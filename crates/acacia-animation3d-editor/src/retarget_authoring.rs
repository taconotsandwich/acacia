pub use acacia_animation3d::retarget::{
    BonePath, RetargetBoneMapping, RetargetChain, RetargetChainMapping, RetargetError,
    RetargetGoal, RetargetGoalSpace, RetargetMap, RetargetMapDescriptor, RetargetMapSource,
    RetargetRootMotion, RetargetTranslation, UnmappedBonePolicy,
};
pub use acacia_animation3d::{AnimationClip3D, Skeleton};
use acacia_core::AssetId;
use glam::Quat;
use toml_edit::{DocumentMut, Item, Table, Value};

use acacia_editor::state::SkeletonPoseView;

mod draft;
pub use draft::{RetargetEditorSession, RetargetEditorSnapshot};
mod preview;
pub(crate) use preview::pose_frame;
pub use preview::{
    RetargetMotionPreview, RetargetPoseFrame, RetargetPosePreview, RetargetPreviewSnapshot,
};

/// An editor draft. Edits do not write files or replace the imported runtime map.
#[derive(Debug, Clone)]
pub struct RetargetMapDocument {
    bytes: Vec<u8>,
    source: RetargetMapSource,
}

#[derive(Debug, Clone)]
pub enum RetargetMapEdit {
    SourceSkeleton(AssetId),
    TargetSkeleton(AssetId),
    RestAlignment(Quat),
    TranslationScale(f32),
    UnmappedBones(UnmappedBonePolicy),
    AppendMapping(RetargetBoneMapping),
    SetMapping {
        index: usize,
        mapping: RetargetBoneMapping,
    },
    RemoveMapping {
        index: usize,
    },
    AppendChain(RetargetChainMapping),
    SetChain {
        index: usize,
        mapping: RetargetChainMapping,
    },
    RemoveChain {
        index: usize,
    },
    RootMotion(Option<RetargetRootMotion>),
}

#[derive(Debug, thiserror::Error)]
pub enum RetargetAuthoringError {
    #[error(transparent)]
    Project(#[from] acacia_editor::project::EditorProjectError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid retarget source: {0}")]
    Source(String),
    #[error("retarget row index {0} is out of range")]
    MappingIndex(usize),
    #[error("no retarget map is open")]
    NoOpenMap,
    #[error("apply or discard the open retarget draft first")]
    UnsavedDraft,
    #[error("the retarget source changed outside this editor; reload it before saving")]
    ExternalSourceChange,
    #[error(transparent)]
    Validation(#[from] RetargetError),
    #[error(transparent)]
    Sampling(#[from] acacia_animation3d::clip_source::ClipSampleError),
}

impl RetargetMapDocument {
    pub fn parse(bytes: &[u8]) -> Result<Self, RetargetAuthoringError> {
        let text = std::str::from_utf8(bytes).map_err(source_error)?;
        let source: RetargetMapSource = toml::from_str(text).map_err(source_error)?;
        source.validate_header()?;
        Ok(Self {
            bytes: bytes.to_vec(),
            source,
        })
    }

    pub fn new(descriptor: RetargetMapDescriptor) -> Result<Self, RetargetAuthoringError> {
        let text = toml::to_string(&RetargetMapSource::new(descriptor)).map_err(source_error)?;
        Self::parse(text.as_bytes())
    }

    pub fn descriptor(&self) -> &RetargetMapDescriptor {
        &self.source.map
    }
    pub fn source_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn validate(
        &self,
        source: &Skeleton,
        target: &Skeleton,
    ) -> Result<RetargetMap, RetargetAuthoringError> {
        Ok(self.source.map.compile(source, target)?)
    }

    /// Explicit authoring action: fill only unambiguous, equal full paths.
    /// Existing mappings and unmatched bones are never guessed or overwritten.
    pub fn match_exact_paths(
        &self,
        source: &SkeletonPoseView,
        target: &SkeletonPoseView,
    ) -> Result<Self, RetargetAuthoringError> {
        use acacia_animation3d::retarget::{BonePath, RetargetTranslation};
        use std::collections::BTreeMap;

        let counts = |pose: &SkeletonPoseView| {
            let mut counts = BTreeMap::new();
            for bone in &pose.bones {
                *counts.entry(bone.path.clone()).or_insert(0usize) += 1;
            }
            counts
        };
        let source_paths = counts(source);
        let target_paths = counts(target);
        let mut candidate = self.clone();
        for bone in &target.bones {
            if source_paths.get(&bone.path) == Some(&1)
                && target_paths.get(&bone.path) == Some(&1)
                && !self
                    .descriptor()
                    .mappings
                    .iter()
                    .any(|mapping| mapping.target.0 == bone.path)
                && !self
                    .descriptor()
                    .chains
                    .iter()
                    .any(|chain| chain_covers(&chain.target, &bone.path))
            {
                candidate =
                    candidate.edited(RetargetMapEdit::AppendMapping(RetargetBoneMapping {
                        source: BonePath(bone.path.clone()),
                        target: BonePath(bone.path.clone()),
                        optional: false,
                        translation: RetargetTranslation::RestPose,
                        relative_scale: false,
                    }))?;
            }
        }
        Ok(candidate)
    }

    /// Check the saved revision, not the current draft bytes, before applying a write.
    pub fn check_saved_source(saved: &[u8], current: &[u8]) -> Result<(), RetargetAuthoringError> {
        if saved == current {
            Ok(())
        } else {
            Err(RetargetAuthoringError::ExternalSourceChange)
        }
    }

    /// Change only the selected fields; untouched tables and comments stay intact.
    /// Invalid bone references may exist in a draft, but `validate` must pass before save.
    pub fn edited(&self, edit: RetargetMapEdit) -> Result<Self, RetargetAuthoringError> {
        let mut document = std::str::from_utf8(&self.bytes)
            .map_err(source_error)?
            .parse::<DocumentMut>()
            .map_err(source_error)?;
        if document.get("map").is_some_and(Item::is_inline_table) {
            let item = document.as_table_mut().remove("map").expect("map exists");
            if let Item::Value(Value::InlineTable(table)) = item {
                document
                    .as_table_mut()
                    .insert("map", Item::Table(table.into_table()));
            }
        }
        let map = document
            .get_mut("map")
            .and_then(Item::as_table_mut)
            .ok_or_else(|| RetargetAuthoringError::Source("'map' must be a table".into()))?;
        match edit {
            RetargetMapEdit::SourceSkeleton(id) => {
                set_value(map, "source_skeleton", id.to_string().into())
            }
            RetargetMapEdit::TargetSkeleton(id) => {
                set_value(map, "target_skeleton", id.to_string().into())
            }
            RetargetMapEdit::RestAlignment(rotation) => {
                let mut values = toml_edit::Array::new();
                for value in rotation.to_array() {
                    values.push(f64::from(value));
                }
                set_value(map, "rest_alignment", values.into());
            }
            RetargetMapEdit::TranslationScale(scale) => {
                set_value(map, "translation_scale", f64::from(scale).into())
            }
            RetargetMapEdit::UnmappedBones(policy) => set_value(
                map,
                "unmapped_bones",
                match policy {
                    UnmappedBonePolicy::RestPose => "RestPose",
                    UnmappedBonePolicy::Reject => "Reject",
                }
                .into(),
            ),
            RetargetMapEdit::AppendMapping(mapping) => {
                edit_rows(map, "mappings", None, Some(row_table(&mapping)?))?
            }
            RetargetMapEdit::SetMapping { index, mapping } => {
                edit_rows(map, "mappings", Some(index), Some(row_table(&mapping)?))?
            }
            RetargetMapEdit::RemoveMapping { index } => {
                edit_rows(map, "mappings", Some(index), None)?
            }
            RetargetMapEdit::AppendChain(chain) => {
                edit_rows(map, "chains", None, Some(row_table(&chain)?))?
            }
            RetargetMapEdit::SetChain { index, mapping } => {
                edit_rows(map, "chains", Some(index), Some(row_table(&mapping)?))?
            }
            RetargetMapEdit::RemoveChain { index } => edit_rows(map, "chains", Some(index), None)?,
            RetargetMapEdit::RootMotion(root) => {
                if let Some(root) = root {
                    let table = toml::to_string(&root)
                        .map_err(source_error)?
                        .parse::<DocumentMut>()
                        .map_err(source_error)?
                        .into_table();
                    match map.get_mut("root_motion") {
                        Some(Item::Table(current)) => replace_fields(current, table),
                        Some(Item::Value(Value::InlineTable(current))) => {
                            let replacement = table.into_inline_table();
                            for (key, value) in replacement.iter() {
                                current.insert(key, value.clone());
                            }
                        }
                        _ => {
                            map.insert("root_motion", Item::Table(table));
                        }
                    }
                } else {
                    map.remove("root_motion");
                }
            }
        }
        Self::parse(document.to_string().as_bytes())
    }
}

/// Whether a chain walks through the bone at `path`.
pub fn chain_covers(chain: &RetargetChain, path: &[String]) -> bool {
    path.starts_with(&chain.root.0) && chain.tip.0.starts_with(path)
}

fn source_error(error: impl std::fmt::Display) -> RetargetAuthoringError {
    RetargetAuthoringError::Source(error.to_string())
}

fn set_value(table: &mut Table, key: &str, mut value: Value) {
    if let Some(current) = table.get(key).and_then(Item::as_value) {
        *value.decor_mut() = current.decor().clone();
    }
    table.insert(key, Item::Value(value));
}

/// A field the replacement leaves out, such as a cleared goal, goes with it.
fn replace_fields(current: &mut Table, replacement: Table) {
    current.retain(|key, _| replacement.contains_key(key));
    for (key, item) in replacement {
        match (current.get_mut(&key), item) {
            (Some(Item::Table(nested)), Item::Value(Value::InlineTable(fields))) => {
                replace_fields(nested, fields.into_table());
            }
            (_, Item::Value(value)) => set_value(current, &key, value),
            _ => {}
        }
    }
}

fn row_table(row: &impl serde::Serialize) -> Result<Table, RetargetAuthoringError> {
    let mut table = toml::to_string(row)
        .map_err(source_error)?
        .parse::<DocumentMut>()
        .map_err(source_error)?
        .into_table();
    // A row's nested tables stay in the row, not after it as sections of their own.
    for (_, item) in table.iter_mut() {
        item.make_value();
    }
    Ok(table)
}

fn edit_rows(
    map: &mut Table,
    key: &str,
    index: Option<usize>,
    replacement: Option<Table>,
) -> Result<(), RetargetAuthoringError> {
    let rows = map
        .entry(key)
        .or_insert_with(|| Item::ArrayOfTables(Default::default()));
    match rows {
        Item::ArrayOfTables(tables) => {
            if let Some(index) = index {
                let current = tables
                    .get_mut(index)
                    .ok_or(RetargetAuthoringError::MappingIndex(index))?;
                if let Some(replacement) = replacement {
                    replace_fields(current, replacement);
                } else {
                    tables.remove(index);
                }
            } else if let Some(replacement) = replacement {
                tables.push(replacement);
            }
            // An empty array of tables would disappear from TOML and lose the required field.
            if tables.is_empty() {
                *rows = toml_edit::value(toml_edit::Array::new());
            }
        }
        Item::Value(Value::Array(array)) => {
            if let Some(index) = index {
                let current = array
                    .get_mut(index)
                    .ok_or(RetargetAuthoringError::MappingIndex(index))?;
                if let Some(replacement) = replacement {
                    let current = current
                        .as_inline_table_mut()
                        .ok_or_else(|| source_error("a row must be a table"))?;
                    current.retain(|key, _| replacement.contains_key(key));
                    for (key, mut value) in replacement.into_inline_table() {
                        if let Some(previous) = current.get(&key) {
                            *value.decor_mut() = previous.decor().clone();
                        }
                        current.insert(&key, value);
                    }
                } else {
                    array.remove(index);
                }
            } else if let Some(replacement) = replacement {
                // Retain the authored inline representation, including existing entry comments.
                array.push(Value::InlineTable(replacement.into_inline_table()));
            }
        }
        _ => return Err(source_error("rows must be an array of tables")),
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/retarget_authoring.rs"]
mod tests;
