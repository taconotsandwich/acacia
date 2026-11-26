pub use acacia_animation3d::motion_matching::builder::{
    MotionDatabaseBuildConfig, MotionDatabaseBuildError,
};
pub use acacia_animation3d::motion_matching::database::MotionDatabase;
pub use acacia_animation3d::motion_matching::features::FeatureWeights;
pub use acacia_animation3d::motion_matching::source::{
    MotionDatabaseClip, MotionDatabaseRetarget, MotionDatabaseSource,
};
use acacia_core::AssetId;
use toml_edit::DocumentMut;

use crate::montage_authoring::{merge_table, shorten_floats};

mod draft;
pub use draft::{
    MotionDatabaseBone, MotionDatabaseCheck, MotionDatabaseEditorSession,
    MotionDatabaseEditorSnapshot,
};
mod preview;
pub use preview::{
    MotionDatabaseCandidate, MotionDatabasePlayback, MotionDatabasePlayer,
    MotionDatabasePreviewSnapshot, MotionDatabaseQuery, MotionSearchSettings,
};

/// An editor draft. Edits do not write files or replace the imported database.
#[derive(Debug, Clone)]
pub struct MotionDatabaseDocument {
    bytes: Vec<u8>,
    source: MotionDatabaseSource,
}

/// One authored change. A draft may not bake in between; applying it must.
#[derive(Debug, Clone)]
pub enum MotionDatabaseEdit {
    Skeleton(AssetId),
    SampleRate(f32),
    Weights(FeatureWeights),
    AddPoseBone(String),
    SetPoseBone {
        index: usize,
        bone: String,
    },
    RemovePoseBone {
        index: usize,
    },
    AddTrajectoryTime(f32),
    SetTrajectoryTime {
        index: usize,
        time: f32,
    },
    RemoveTrajectoryTime {
        index: usize,
    },
    AddClip(MotionDatabaseClip),
    SetClip {
        index: usize,
        clip: MotionDatabaseClip,
    },
    RemoveClip {
        index: usize,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum MotionDatabaseAuthoringError {
    #[error(transparent)]
    Project(#[from] acacia_editor::project::EditorProjectError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid motion database source: {0}")]
    Source(String),
    #[error("pose bone {0} does not exist")]
    PoseBoneIndex(usize),
    #[error("trajectory time {0} does not exist")]
    TrajectoryTimeIndex(usize),
    #[error("database clip {0} does not exist")]
    ClipIndex(usize),
    #[error("no motion database is open")]
    NoOpenDatabase,
    #[error("apply or discard the open motion database draft first")]
    UnsavedDraft,
    #[error("the motion database source changed outside this editor; reload it before saving")]
    ExternalSourceChange,
    /// What the draft or the assets it names stop from baking.
    #[error("{0}")]
    Incompatible(String),
}

/// The part of a draft a problem belongs to, so the panel can show it there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionDatabaseSubject {
    Skeleton,
    Config,
    PoseBone(usize),
    Clip(usize),
}

/// A reason the draft cannot bake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotionDatabaseDiagnostic {
    pub subject: MotionDatabaseSubject,
    pub message: String,
}

impl MotionDatabaseDocument {
    pub fn parse(bytes: &[u8]) -> Result<Self, MotionDatabaseAuthoringError> {
        let text = std::str::from_utf8(bytes).map_err(source_error)?;
        let source: MotionDatabaseSource = toml::from_str(text).map_err(source_error)?;
        source.validate_header().map_err(source_error)?;
        Ok(Self {
            bytes: bytes.to_vec(),
            source,
        })
    }

    pub fn new(source: MotionDatabaseSource) -> Result<Self, MotionDatabaseAuthoringError> {
        let text = render(&source)?.to_string();
        Self::parse(text.as_bytes())
    }

    pub fn source(&self) -> &MotionDatabaseSource {
        &self.source
    }

    pub fn source_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Check the saved revision, not the current draft bytes, before applying a write.
    pub fn check_saved_source(
        saved: &[u8],
        current: &[u8],
    ) -> Result<(), MotionDatabaseAuthoringError> {
        if saved == current {
            Ok(())
        } else {
            Err(MotionDatabaseAuthoringError::ExternalSourceChange)
        }
    }

    /// Change only what the edit changed: untouched values keep their comments.
    pub fn edited(&self, edit: MotionDatabaseEdit) -> Result<Self, MotionDatabaseAuthoringError> {
        let mut source = self.source.clone();
        apply_edit(&mut source, edit)?;
        let next = render(&source)?;
        let mut document = std::str::from_utf8(&self.bytes)
            .map_err(source_error)?
            .parse::<DocumentMut>()
            .map_err(source_error)?;
        merge_table(document.as_table_mut(), next.as_table());
        let merged = Self::parse(document.to_string().as_bytes())?;
        if merged.source() == &source {
            return Ok(merged);
        }
        // Hand-authored layout the merge cannot follow: comments give way to the edit.
        Self::parse(next.to_string().as_bytes())
    }
}

fn apply_edit(
    source: &mut MotionDatabaseSource,
    edit: MotionDatabaseEdit,
) -> Result<(), MotionDatabaseAuthoringError> {
    use MotionDatabaseAuthoringError::{ClipIndex, PoseBoneIndex, TrajectoryTimeIndex};
    let config = &mut source.config;
    match edit {
        MotionDatabaseEdit::Skeleton(skeleton) => source.skeleton = skeleton,
        MotionDatabaseEdit::SampleRate(rate) => config.sample_rate = rate,
        MotionDatabaseEdit::Weights(weights) => config.weights = weights,
        MotionDatabaseEdit::AddPoseBone(bone) => config.pose_bones.push(bone),
        MotionDatabaseEdit::SetPoseBone { index, bone } => {
            *config
                .pose_bones
                .get_mut(index)
                .ok_or(PoseBoneIndex(index))? = bone;
        }
        MotionDatabaseEdit::RemovePoseBone { index } => {
            remove(&mut config.pose_bones, index).ok_or(PoseBoneIndex(index))?;
        }
        MotionDatabaseEdit::AddTrajectoryTime(time) => config.trajectory_times.push(time),
        MotionDatabaseEdit::SetTrajectoryTime { index, time } => {
            *config
                .trajectory_times
                .get_mut(index)
                .ok_or(TrajectoryTimeIndex(index))? = time;
        }
        MotionDatabaseEdit::RemoveTrajectoryTime { index } => {
            remove(&mut config.trajectory_times, index).ok_or(TrajectoryTimeIndex(index))?;
        }
        MotionDatabaseEdit::AddClip(clip) => source.clips.push(clip),
        MotionDatabaseEdit::SetClip { index, clip } => {
            *source.clips.get_mut(index).ok_or(ClipIndex(index))? = clip;
        }
        MotionDatabaseEdit::RemoveClip { index } => {
            remove(&mut source.clips, index).ok_or(ClipIndex(index))?;
        }
    }
    Ok(())
}

fn remove<T>(items: &mut Vec<T>, index: usize) -> Option<T> {
    (index < items.len()).then(|| items.remove(index))
}

fn source_error(error: impl std::fmt::Display) -> MotionDatabaseAuthoringError {
    MotionDatabaseAuthoringError::Source(error.to_string())
}

fn render(source: &MotionDatabaseSource) -> Result<DocumentMut, MotionDatabaseAuthoringError> {
    let mut document = toml::to_string(source)
        .map_err(source_error)?
        .parse::<DocumentMut>()
        .map_err(source_error)?;
    shorten_floats(document.as_table_mut());
    Ok(document)
}

#[cfg(test)]
#[path = "tests/motion_database_authoring.rs"]
mod tests;
