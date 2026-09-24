use super::*;
use crate::clip::{AnimationClip3D, BoneTrack};
use crate::morph::MorphTrack;

pub struct SegmentedClip {
    pub clip: AnimationClip3D,
    pub segments: Vec<BakedClipSegment>,
}

pub struct BakedClipSegment {
    pub id: AssetId,
    pub fragment: String,
    pub bytes: Vec<u8>,
}

impl AnimationClip3D {
    /// Split an already compressed clip without re-quantizing keys. Timing,
    /// tags, sync markers, additive reference and root motion remain resident.
    pub fn segmented(
        &self,
        owner_id: AssetId,
        prefix: &str,
        seconds: f32,
    ) -> Result<SegmentedClip, ClipStreamError> {
        self.validate_tracks()?;
        let source = self.tracks.resident()?;
        if owner_id == AssetId::NIL
            || !seconds.is_finite()
            || seconds <= 0.0
            || self.duration <= 0.0
        {
            return Err(ClipStreamError::Invalid(
                "segmentation requires an asset id and positive finite durations".into(),
            ));
        }
        if !prefix.is_empty()
            && prefix.split('/').any(|part| {
                part.is_empty() || part == "." || part == ".." || part.contains(['#', '\\'])
            })
        {
            return Err(ClipStreamError::Invalid(
                "segment prefix must be a relative asset fragment".into(),
            ));
        }
        let count = (f64::from(self.duration) / f64::from(seconds)).ceil();
        if count > f64::from(u16::MAX) {
            return Err(ClipStreamError::Invalid(
                "clip requires too many segments".into(),
            ));
        }
        let mut references = Vec::new();
        let mut segments = Vec::new();
        let mut start = 0.0;
        for index in 0..count as usize {
            let end =
                (f64::from(seconds) * (index + 1) as f64).min(f64::from(self.duration)) as f32;
            let segment = ClipSegment {
                magic: 0x414e_5347,
                version: 1,
                start,
                end,
                tracks: source.window(start, end)?,
                content_hash: 0,
                byte_count: 0,
            };
            segment.validate()?;
            let bytes = crate::asset_codec::encode(&segment)
                .map_err(|error| ClipStreamError::Invalid(error.to_string()))?;
            let content_hash = xxhash_rust::xxh3::xxh3_128(&bytes);
            let fragment = if prefix.is_empty() {
                format!("segment/{index}/{content_hash:032x}.acaciadata")
            } else {
                format!("{prefix}/segment/{index}/{content_hash:032x}.acaciadata")
            };
            let id = AssetId::subasset(owner_id, &fragment);
            references.push(ClipSegmentRef {
                id,
                start,
                end,
                content_hash,
            });
            segments.push(BakedClipSegment {
                id,
                fragment,
                bytes,
            });
            start = end;
        }
        let index = ClipSegmentIndex {
            track_count: u32::try_from(source.bones.len() + source.morphs.len())
                .map_err(|_| ClipStreamError::Invalid("too many animation tracks".into()))?,
            segments: references,
        };
        index.validate(self.duration)?;
        let mut clip = self.clone();
        clip.tracks = ClipTrackStorage::Segmented(index);
        Ok(SegmentedClip { clip, segments })
    }
}

impl ClipTracks {
    fn window(&self, start: f32, end: f32) -> Result<Self, ClipStreamError> {
        let bones = self
            .bones
            .iter()
            .map(|track| {
                Ok(BoneTrack {
                    bone_index: track.bone_index,
                    translations: track.translations.window(start, end)?,
                    rotations: track.rotations.window(start, end)?,
                    scales: track.scales.window(start, end)?,
                })
            })
            .collect::<Result<_, String>>()
            .map_err(ClipStreamError::Invalid)?;
        let morphs = self
            .morphs
            .iter()
            .map(|track| {
                Ok(MorphTrack {
                    target_name: track.target_name.clone(),
                    weights: track.weights.window(start, end)?,
                })
            })
            .collect::<Result<_, String>>()
            .map_err(ClipStreamError::Invalid)?;
        Ok(Self { bones, morphs })
    }
}
