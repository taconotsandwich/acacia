//! Authored `.acaciadata` source descriptor and compiler for [`Montage2D`].

use std::collections::HashSet;

use acacia_animation_core::TagPayload;
use acacia_animation_core::engine::animation_tag_new;
use acacia_core::{Asset, AssetId};
use serde::{Deserialize, Serialize};

use super::{
    BlendParams2D, MAX_MONTAGE_SECTION_TAGS_2D, MAX_MONTAGE_SECTIONS_2D, Montage2D, MontageInterruption2D,
    MontageSection2D,
};

/// Authored `.acaciadata` envelope for a 2D skeletal montage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Montage2DSource {
    #[serde(rename = "type")]
    type_name: String,
    pub montage: Montage2DDescriptor,
}

impl Montage2DSource {
    pub fn new(montage: Montage2DDescriptor) -> Self {
        Self {
            type_name: Montage2D::TYPE_NAME.into(),
            montage,
        }
    }

    pub fn validate_header(&self) -> Result<(), InvalidMontage2D> {
        if self.type_name != Montage2D::TYPE_NAME {
            return Err(invalid("the authored source has the wrong asset type"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Montage2DDescriptor {
    pub slot: String,
    pub blend_in: BlendParams2D,
    pub blend_out: BlendParams2D,
    pub blend_out_trigger: f32,
    #[serde(default)]
    pub interruption: MontageInterruption2D,
    pub sections: Vec<Montage2DSectionDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Montage2DSectionDescriptor {
    pub name: String,
    pub clip: AssetId,
    pub clip_start: f32,
    pub clip_end: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_section: Option<String>,
    pub speed: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Montage2DEventDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Montage2DEventDescriptor {
    pub name: String,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidMontage2D(pub String);

fn invalid(message: impl Into<String>) -> InvalidMontage2D {
    InvalidMontage2D(message.into())
}

impl Montage2DDescriptor {
    pub fn validate(&self) -> Result<(), InvalidMontage2D> {
        if self.slot.trim().is_empty() {
            return Err(invalid("the montage names no slot"));
        }
        for (label, blend) in [("blend-in", self.blend_in), ("blend-out", self.blend_out)] {
            non_negative(label, blend.duration)?;
            blend
                .curve
                .validate()
                .map_err(|error| invalid(format!("{label} curve: {error}")))?;
        }
        non_negative("the blend-out trigger", self.blend_out_trigger)?;
        if self.sections.is_empty() {
            return Err(invalid("the montage has no sections"));
        }
        if self.sections.len() > MAX_MONTAGE_SECTIONS_2D {
            return Err(invalid(format!(
                "montage section count {} exceeds maximum {MAX_MONTAGE_SECTIONS_2D}",
                self.sections.len()
            )));
        }
        let mut names = HashSet::with_capacity(self.sections.len());
        for section in &self.sections {
            if section.name.trim().is_empty() {
                return Err(invalid("a section has no name"));
            }
            if !names.insert(section.name.as_str()) {
                return Err(invalid(format!("section {:?} is named twice", section.name)));
            }
        }
        for section in &self.sections {
            section.validate(&names)?;
        }
        Ok(())
    }

    /// Compiles the authored descriptor against each clip's duration.
    pub fn compile(&self, clip_duration: impl Fn(AssetId) -> Option<f32>) -> Result<Montage2D, InvalidMontage2D> {
        self.validate()?;
        for section in &self.sections {
            let Some(duration) = clip_duration(section.clip) else {
                return Err(invalid(format!(
                    "section {:?} uses clip {}, which cannot be read",
                    section.name, section.clip
                )));
            };
            if section.clip_end > duration + 1e-6 {
                return Err(invalid(format!(
                    "section {:?} ends at {} past its clip's {duration} seconds",
                    section.name, section.clip_end
                )));
            }
        }
        Ok(Montage2D {
            version: 0,
            slot: self.slot.clone(),
            sections: self.sections.iter().map(Montage2DSectionDescriptor::compile).collect(),
            duration: self.sections.iter().map(|s| s.clip_end - s.clip_start).sum(),
            blend_in: self.blend_in,
            blend_out: self.blend_out,
            blend_out_trigger: self.blend_out_trigger,
            interruption: self.interruption,
        })
    }
}

impl Montage2DSectionDescriptor {
    fn validate(&self, sections: &HashSet<&str>) -> Result<(), InvalidMontage2D> {
        let name = &self.name;
        if self.clip == AssetId::NIL {
            return Err(invalid(format!("section {name:?} has a nil clip id")));
        }
        if !(self.clip_start.is_finite() && self.clip_end.is_finite())
            || self.clip_start < 0.0
            || self.clip_start >= self.clip_end
        {
            return Err(invalid(format!(
                "section {name:?} needs 0 <= start < end, not {} to {}",
                self.clip_start, self.clip_end
            )));
        }
        if !self.speed.is_finite() || self.speed == 0.0 {
            return Err(invalid(format!(
                "section {name:?} needs a finite, nonzero rate, not {}",
                self.speed
            )));
        }
        if let Some(next) = &self.next_section
            && !sections.contains(next.as_str())
        {
            return Err(invalid(format!(
                "section {name:?} links to {next:?}, which does not exist"
            )));
        }
        if self.events.len() > MAX_MONTAGE_SECTION_TAGS_2D {
            return Err(invalid(format!(
                "section {name:?} event count {} exceeds maximum {MAX_MONTAGE_SECTION_TAGS_2D}",
                self.events.len()
            )));
        }
        let span = self.clip_end - self.clip_start;
        for event in &self.events {
            if event.name.trim().is_empty() {
                return Err(invalid(format!("section {name:?} has an unnamed event")));
            }
            if !(event.start.is_finite() && event.end.is_finite())
                || event.start < 0.0
                || event.start > event.end
                || event.end > span + 1e-6
            {
                return Err(invalid(format!(
                    "event {:?} needs 0 <= start <= end <= {span} on section {name:?}",
                    event.name
                )));
            }
        }
        Ok(())
    }

    fn compile(&self) -> MontageSection2D {
        MontageSection2D {
            name: self.name.clone(),
            clip: self.clip,
            clip_start: self.clip_start,
            clip_end: self.clip_end,
            next_section: self.next_section.clone(),
            speed: self.speed,
            tags: self
                .events
                .iter()
                .map(|event| animation_tag_new(event.name.clone(), event.start, event.end, TagPayload::None))
                .collect(),
        }
    }
}

fn non_negative(label: &str, value: f32) -> Result<(), InvalidMontage2D> {
    if !value.is_finite() || value < 0.0 {
        return Err(invalid(format!(
            "{label} needs a finite time of 0 or more, not {value}"
        )));
    }
    Ok(())
}
