use super::{GameViewSettings, GameViewSize};

const PRESETS: i32 = 12;
const MAX_CUSTOM: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameViewCustomSize {
    pub label: String,
    pub size: GameViewSize,
}

impl GameViewSize {
    pub fn validate_custom(self) -> Result<(), String> {
        let (width, height) = match self {
            Self::Aspect { width, height } | Self::Fixed { width, height } => (width, height),
            _ => return Err("Choose an aspect ratio or a fixed resolution".into()),
        };
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return Err("Width and height must each be between 1 and 4096".into());
        }
        Ok(())
    }

    fn same_value(self, other: Self) -> bool {
        match (self, other) {
            (
                Self::Aspect {
                    width: a,
                    height: b,
                },
                Self::Aspect {
                    width: c,
                    height: d,
                },
            ) => u64::from(a) * u64::from(d) == u64::from(c) * u64::from(b),
            _ => self == other,
        }
    }
}

impl GameViewSettings {
    pub fn offered_sizes(&self, player: (u32, u32)) -> Vec<GameViewSize> {
        Self::sizes(player)
            .into_iter()
            .chain(self.custom.iter().map(|entry| entry.size))
            .collect()
    }

    pub fn labels(&self, player: (u32, u32)) -> Vec<String> {
        Self::sizes(player)
            .into_iter()
            .map(GameViewSize::label)
            .chain(
                self.custom
                    .iter()
                    .map(|entry| format!("{} ({})", entry.label, entry.size.label())),
            )
            .collect()
    }

    pub fn custom_entry(&self, index: i32) -> Option<&GameViewCustomSize> {
        self.custom
            .get(usize::try_from(index.checked_sub(PRESETS)?).ok()?)
    }

    fn custom_index(&self, index: i32) -> Result<usize, String> {
        self.custom_entry(index)
            .ok_or_else(|| "Unknown custom Game View size".to_owned())?;
        Ok((index - PRESETS) as usize)
    }

    pub fn upsert_custom(
        &mut self,
        index: Option<i32>,
        label: &str,
        size: GameViewSize,
    ) -> Result<i32, String> {
        let replace = index.map(|index| self.custom_index(index)).transpose()?;
        let label = label.trim();
        if label.is_empty() || label.chars().count() > 64 || label.chars().any(char::is_control) {
            return Err("Label must contain 1 to 64 characters without control characters".into());
        }
        size.validate_custom()?;
        if Self::sizes((0, 0))
            .into_iter()
            .any(|preset| preset.same_value(size))
            || self
                .custom
                .iter()
                .enumerate()
                .any(|(at, entry)| Some(at) != replace && entry.size.same_value(size))
        {
            return Err("A Game View size with this value already exists".into());
        }
        let entry = GameViewCustomSize {
            label: label.to_owned(),
            size,
        };
        let at = if let Some(at) = replace {
            self.custom[at] = entry;
            at
        } else {
            if self.custom.len() >= MAX_CUSTOM {
                return Err("At most 64 custom Game View sizes can be saved".into());
            }
            self.custom.push(entry);
            self.custom.len() - 1
        };
        Ok(PRESETS + at as i32)
    }

    pub fn remove_custom(&mut self, index: i32) -> Result<(), String> {
        let at = self.custom_index(index)?;
        self.custom.remove(at);
        if self.profile_index == index {
            self.profile_index = 0;
        } else if self.profile_index > index {
            self.profile_index -= 1;
        }
        Ok(())
    }
}
