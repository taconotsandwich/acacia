mod custom;
pub use custom::GameViewCustomSize;
mod transform;
pub use transform::{GameViewScale, GameViewTransform};
pub(crate) mod storage;

/// Failure validating or updating Game View presentation settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GameViewError {
    #[error("Choose an aspect ratio or a fixed resolution")]
    InvalidCustomKind,
    #[error("Width and height must each be between 1 and 4096")]
    DimensionsOutOfRange,
    #[error("Unknown custom Game View size")]
    UnknownCustomSize,
    #[error("Label must contain 1 to 64 characters without control characters")]
    InvalidLabel,
    #[error("A Game View size with this value already exists")]
    DuplicateSize,
    #[error("At most 64 custom Game View sizes can be saved")]
    TooManyCustomSizes,
    #[error("Game View scale must be Fit or a positive value up to 5x")]
    InvalidScale,
    #[error("Unknown Game View size")]
    UnknownSize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameViewSettings {
    pub profile_index: i32,
    pub scale: GameViewScale,
    pub pan: [f32; 2],
    custom: Vec<GameViewCustomSize>,
}

impl GameViewSettings {
    pub fn sizes((width, height): (u32, u32)) -> [GameViewSize; 12] {
        [
            GameViewSize::Free,
            GameViewSize::Player { width, height },
            GameViewSize::Aspect { width: 16, height: 9 },
            GameViewSize::Aspect { width: 16, height: 10 },
            GameViewSize::Aspect { width: 4, height: 3 },
            GameViewSize::Aspect { width: 5, height: 4 },
            GameViewSize::Aspect { width: 21, height: 9 },
            GameViewSize::Aspect { width: 9, height: 16 },
            GameViewSize::Fixed {
                width: 1280,
                height: 720,
            },
            GameViewSize::Fixed {
                width: 1920,
                height: 1080,
            },
            GameViewSize::Fixed {
                width: 2560,
                height: 1440,
            },
            GameViewSize::Fixed {
                width: 3840,
                height: 2160,
            },
        ]
    }

    pub fn size(&self, player: (u32, u32)) -> Option<GameViewSize> {
        let index = usize::try_from(self.profile_index).ok()?;
        Self::sizes(player)
            .get(index)
            .copied()
            .or_else(|| self.custom_entry(self.profile_index).map(|entry| entry.size))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum GameViewSize {
    Free,
    Player { width: u32, height: u32 },
    Aspect { width: u32, height: u32 },
    Fixed { width: u32, height: u32 },
}

impl GameViewSize {
    pub fn label(self) -> String {
        match self {
            Self::Free => "Free".to_owned(),
            Self::Player { width, height } => format!("Player ({width} x {height})"),
            Self::Aspect { width, height } => format!("{width}:{height}"),
            Self::Fixed { width, height } => format!("{width} x {height}"),
        }
    }

    pub fn aspect(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Player { width, height } | Self::Aspect { width, height } | Self::Fixed { width, height } => {
                Some(width.max(1) as f32 / height.max(1) as f32)
            }
        }
    }

    /// Resolve the game's render size from the panel in physical pixels.
    /// Presentation scale and pan never participate in this calculation.
    pub fn resolve(self, panel: (u32, u32), display_scale: f32) -> (u32, u32) {
        match self {
            Self::Free => panel,
            Self::Player { width, height } => {
                let physical =
                    |value: u32| ((value.max(1) as f32 * display_scale.max(1.0e-3)).round() as u32).clamp(1, 4096);
                (physical(width), physical(height))
            }
            Self::Fixed { width, height } => (width, height),
            Self::Aspect { width, height } => {
                let width = u64::from(width.max(1));
                let height = u64::from(height.max(1));
                let (panel_w, panel_h) = (u64::from(panel.0), u64::from(panel.1));
                if panel_w * height > panel_h * width {
                    (((panel_h * width / height) as u32).max(1), panel.1)
                } else {
                    (panel.0, ((panel_w * height / width) as u32).max(1))
                }
            }
        }
    }
}
