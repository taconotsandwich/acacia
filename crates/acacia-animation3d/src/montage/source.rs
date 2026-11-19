use std::collections::HashSet;

use acacia_core::Asset;

use crate::tags::TagPayload;

use super::*;

/// The authored `.acaciadata` envelope; the montage is compiled against imported clips.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MontageSource {
    #[serde(rename = "type")]
    type_name: String,
    pub montage: MontageDescriptor,
}

impl MontageSource {
    pub fn new(montage: MontageDescriptor) -> Self {
        Self {
            type_name: Montage::TYPE_NAME.into(),
            montage,
        }
    }

    pub fn validate_header(&self) -> Result<(), InvalidMontage> {
        if self.type_name != Montage::TYPE_NAME {
            return Err(invalid("the authored source has the wrong asset type"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MontageDescriptor {
    pub slot: String,
    pub root_motion: bool,
    pub blend_in: BlendParams,
    pub blend_out: BlendParams,
    pub blend_out_trigger: f32,
    pub interruption: MontageInterruption,
    pub sections: Vec<MontageSectionDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MontageSectionDescriptor {
    pub name: String,
    pub clip: ClipSource,
    pub clip_start: f32,
    pub clip_end: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_section: Option<String>,
    pub speed: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<MontageEventDescriptor>,
}

/// A range from `start` to `end` in clip seconds from the section's start. Equal
/// times make a marker, which fires when the cursor crosses it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MontageEventDescriptor {
    pub name: String,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidMontage(pub String);

fn invalid(message: impl Into<String>) -> InvalidMontage {
    InvalidMontage(message.into())
}

impl MontageDescriptor {
    /// Everything the document can answer by itself.
    pub fn validate(&self) -> Result<(), InvalidMontage> {
        if self.slot.trim().is_empty() {
            return Err(invalid("the montage names no slot"));
        }
        for (label, blend) in [("blend-in", self.blend_in), ("blend-out", self.blend_out)] {
            non_negative(label, blend.duration)?;
        }
        non_negative("the blend-out trigger", self.blend_out_trigger)?;
        if self.sections.is_empty() {
            return Err(invalid("the montage has no sections"));
        }
        let mut names = HashSet::with_capacity(self.sections.len());
        for section in &self.sections {
            if section.name.trim().is_empty() {
                return Err(invalid("a section has no name"));
            }
            if !names.insert(section.name.as_str()) {
                return Err(invalid(format!(
                    "section {:?} is named twice",
                    section.name
                )));
            }
        }
        for section in &self.sections {
            section.validate(&names)?;
        }
        Ok(())
    }

    /// The runtime montage, each section checked against its clip's length.
    /// `clip_duration` answers `None` for a clip it cannot read.
    pub fn compile(
        &self,
        clip_duration: impl Fn(&ClipSource) -> Option<f32>,
    ) -> Result<Montage, InvalidMontage> {
        self.validate()?;
        for section in &self.sections {
            let Some(duration) = clip_duration(&section.clip) else {
                return Err(invalid(format!(
                    "section {:?} uses clip {}, which cannot be read",
                    section.name, section.clip.clip_id
                )));
            };
            if section.clip_end > duration {
                return Err(invalid(format!(
                    "section {:?} ends at {} past its clip's {duration} seconds",
                    section.name, section.clip_end
                )));
            }
        }
        Ok(Montage {
            slot: self.slot.clone(),
            sections: self
                .sections
                .iter()
                .map(MontageSectionDescriptor::compile)
                .collect(),
            duration: self
                .sections
                .iter()
                .map(|s| s.clip_end - s.clip_start)
                .sum(),
            blend_in: self.blend_in,
            blend_out: self.blend_out,
            blend_out_trigger: self.blend_out_trigger,
            root_motion: self.root_motion,
            interruption: self.interruption,
        })
    }
}

impl MontageSectionDescriptor {
    fn validate(&self, sections: &HashSet<&str>) -> Result<(), InvalidMontage> {
        let name = &self.name;
        self.clip
            .validate()
            .map_err(|error| invalid(format!("section {name:?}: {error}")))?;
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
        let span = self.clip_end - self.clip_start;
        for event in &self.events {
            if event.name.trim().is_empty() {
                return Err(invalid(format!("section {name:?} has an unnamed event")));
            }
            if !(event.start.is_finite() && event.end.is_finite())
                || event.start < 0.0
                || event.start > event.end
                || event.end > span
            {
                return Err(invalid(format!(
                    "event {:?} needs 0 <= start <= end <= {span} on section {name:?}",
                    event.name
                )));
            }
        }
        Ok(())
    }

    fn compile(&self) -> MontageSection {
        MontageSection {
            name: self.name.clone(),
            clip: self.clip,
            clip_start: self.clip_start,
            clip_end: self.clip_end,
            next_section: self.next_section.clone(),
            speed: self.speed,
            tags: self
                .events
                .iter()
                .map(|event| AnimationTag {
                    name: event.name.clone(),
                    start_time: event.start,
                    end_time: event.end,
                    payload: TagPayload::None,
                })
                .collect(),
        }
    }
}

fn non_negative(label: &str, value: f32) -> Result<(), InvalidMontage> {
    if !value.is_finite() || value < 0.0 {
        return Err(invalid(format!(
            "{label} needs a finite time of 0 or more, not {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/montage/source.rs"]
mod tests;
