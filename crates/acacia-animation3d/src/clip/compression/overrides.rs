use std::fmt::{self, Write};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ClipCompressionError, ClipCompressionSettings, ResolvedClipCompression};
use crate::morph::{parse_scoped_morph_target_name, scoped_morph_target_name};

/// Names a morph weight track in authored settings: `target` for a clip-level
/// track, or `bone/target` for a morph target owned by a skeleton bone. A `\`
/// escapes `/` or `\` inside either name, so every key has one reading.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MorphTrackKey {
    pub bone: Option<String>,
    pub target: String,
}

impl fmt::Display for MorphTrackKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(bone) = &self.bone {
            write_escaped(f, bone)?;
            f.write_char('/')?;
        }
        write_escaped(f, &self.target)
    }
}

fn write_escaped(f: &mut fmt::Formatter<'_>, name: &str) -> fmt::Result {
    for c in name.chars() {
        if matches!(c, '/' | '\\') {
            f.write_char('\\')?;
        }
        f.write_char(c)?;
    }
    Ok(())
}

impl FromStr for MorphTrackKey {
    type Err = ClipCompressionError;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        let invalid = || ClipCompressionError::InvalidMorphKey(key.into());
        let mut names = vec![String::new()];
        let mut chars = key.chars();
        while let Some(c) = chars.next() {
            let c = match c {
                '/' => {
                    names.push(String::new());
                    continue;
                }
                '\\' => chars
                    .next()
                    .filter(|c| matches!(c, '/' | '\\'))
                    .ok_or_else(invalid)?,
                c => c,
            };
            names.last_mut().expect("a name is always open").push(c);
        }
        if names.len() > 2 || names.iter().any(String::is_empty) {
            return Err(invalid());
        }
        let target = names.pop().expect("a name is always open");
        Ok(Self {
            bone: names.pop(),
            target,
        })
    }
}

impl Serialize for MorphTrackKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for MorphTrackKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

impl ClipCompressionSettings {
    /// Whether any override names a skeleton bone and so needs bone names to resolve.
    pub fn names_bones(&self) -> bool {
        !self.bone_tracks.is_empty() || self.morph_tracks.keys().any(|key| key.bone.is_some())
    }

    /// Bind the overrides to the skeleton whose bone names, by index, are
    /// `bone_names`. A bone name the skeleton lacks or repeats is an error.
    pub fn resolve(
        &self,
        bone_names: &[String],
    ) -> Result<ResolvedClipCompression, ClipCompressionError> {
        self.validate()?;
        let mut resolved = ResolvedClipCompression::without_overrides(self);
        for (name, bounds) in &self.bone_tracks {
            let bone = bone_index(bone_names, name, || format!("bone_tracks[\"{name}\"]"))?;
            resolved.bone_tracks.insert(bone, (name.clone(), *bounds));
        }
        for (key, limit) in &self.morph_tracks {
            let track = match &key.bone {
                Some(bone) => scoped_morph_target_name(
                    bone_index(bone_names, bone, || format!("morph_tracks[\"{key}\"]"))?,
                    &key.target,
                ),
                // Bone-owned morph tracks are named by bone, never by their
                // index-based runtime name.
                None if parse_scoped_morph_target_name(&key.target).is_some() => {
                    return Err(ClipCompressionError::InvalidMorphKey(key.to_string()));
                }
                None => key.target.clone(),
            };
            resolved.morph_tracks.insert(track, (key.clone(), *limit));
        }
        Ok(resolved)
    }
}

fn bone_index(
    bone_names: &[String],
    bone: &str,
    setting: impl Fn() -> String,
) -> Result<u16, ClipCompressionError> {
    let mut matches = bone_names
        .iter()
        .enumerate()
        .filter(|(_, name)| *name == bone)
        .map(|(index, _)| u16::try_from(index));
    match (matches.next(), matches.next()) {
        (Some(Ok(index)), None) => Ok(index),
        (Some(_), Some(_)) => Err(ClipCompressionError::AmbiguousBone {
            setting: setting(),
            bone: bone.into(),
        }),
        _ => Err(ClipCompressionError::UnknownBone {
            setting: setting(),
            bone: bone.into(),
        }),
    }
}
