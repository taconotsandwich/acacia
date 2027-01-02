use crate::engine::Validate;
use crate::{AudioError, AudioOwnerId};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioConcurrencyOptions {
    pub groups: Vec<String>,
    /// The game object a group that limits per owner counts this playback for.
    pub owner: Option<AudioOwnerId>,
    /// Exclude this voice from group and engine-capacity stealing. It still
    /// counts toward limits, may become virtual, and can be stopped explicitly.
    pub protected: bool,
}

impl Validate for AudioConcurrencyOptions {
    fn validate(&self) -> Result<(), AudioError> {
        let refuse = |reason| {
            Err(AudioError::InvalidParameter {
                name: "concurrency",
                reason,
            })
        };
        if self.groups.len() > 8 {
            return refuse("at most eight concurrency groups are supported");
        }
        for (index, name) in self.groups.iter().enumerate() {
            if name.trim().is_empty() || name.len() > 256 {
                return refuse("concurrency names need 1 to 256 UTF-8 bytes");
            }
            if self.groups[..index].contains(name) {
                return refuse("duplicate concurrency group");
            }
        }
        Ok(())
    }
}
