/// Paint tool modes shared across 2D and 3D tilemaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TilemapPaintMode {
    Paint = 0,
    Erase = 1,
    Pick = 2,
    BoxFill = 3,
    BoxErase = 4,
    AutoTile = 5,
}

impl TilemapPaintMode {
    /// Every paint mode in wire order.
    pub const ALL: [Self; 6] = [
        Self::Paint,
        Self::Erase,
        Self::Pick,
        Self::BoxFill,
        Self::BoxErase,
        Self::AutoTile,
    ];

    /// Decodes a wire mode integer.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Paint),
            1 => Some(Self::Erase),
            2 => Some(Self::Pick),
            3 => Some(Self::BoxFill),
            4 => Some(Self::BoxErase),
            5 => Some(Self::AutoTile),
            _ => None,
        }
    }

    /// Whether the mode drags a rectangular or cuboid box region.
    pub const fn is_box(self) -> bool {
        matches!(self, Self::BoxFill | Self::BoxErase)
    }

    /// Whether the mode clears tiles rather than placing them.
    pub const fn is_erase(self) -> bool {
        matches!(self, Self::Erase | Self::BoxErase)
    }
}

#[cfg(feature = "plugin")]
mod plugin_facade {
    use crate::dimension::TilemapDimension;
    use crate::routes::api;
    use acacia_editor_rs::{EditorContext, EditorContextError, EditorEventKind};
    use serde::Deserialize;

    use super::TilemapPaintMode;

    /// Failure reading, updating, or subscribing to the shared tilemap session brush.
    #[derive(Debug, thiserror::Error)]
    pub enum TilemapBrushError {
        #[error("Tile ids must be nonnegative or -1")]
        InvalidTileId { tile_id: i32 },
        #[error("Auto-tile set indices must be nonnegative or -1")]
        InvalidAutoTileSet { auto_tile_set: i32 },
        #[error("Auto-tile terrain indices must be nonnegative or -1")]
        InvalidAutoTileTerrain { auto_tile_terrain: i32 },
        #[error("Invalid tilemap brush state: {0}")]
        InvalidState(#[source] serde_json::Error),
        #[error("Invalid tilemap brush mode")]
        InvalidMode { mode: u8 },
        #[error("Invalid tilemap brush tile id")]
        InvalidStateTileId { tile_id: i32 },
        #[error("Invalid tilemap brush auto-tile set")]
        InvalidStateAutoTileSet { auto_tile_set: i32 },
        #[error("Invalid tilemap brush auto-tile terrain")]
        InvalidStateAutoTileTerrain { auto_tile_terrain: i32 },
        #[error("Missing tilemap brush transform state")]
        MissingTransform,
        #[error("Invalid tilemap brush transform: {0}")]
        InvalidTransform(#[source] Box<dyn std::error::Error + Send + Sync>),
        #[error("{0}")]
        EditorContext(#[source] EditorContextError),
    }

    /// Shared dimension-neutral session brush state.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct TilemapBrushState {
        pub tile_id: i32,
        pub mode: TilemapPaintMode,
        pub auto_tile_set: i32,
        pub auto_tile_terrain: i32,
    }

    impl Default for TilemapBrushState {
        fn default() -> Self {
            Self {
                tile_id: -1,
                mode: TilemapPaintMode::Paint,
                auto_tile_set: -1,
                auto_tile_terrain: -1,
            }
        }
    }

    /// Dimension-specific transform state serialized alongside [`TilemapBrushState`].
    pub trait TilemapBrushTransform: Sized + Copy + Eq + std::fmt::Debug {
        const DIMENSION: TilemapDimension;
        type Error: std::error::Error + Send + Sync + 'static;

        fn to_json(&self) -> serde_json::Value;
        fn from_json(value: serde_json::Value) -> Result<Self, Self::Error>;
    }

    /// The session brush shared by the 2D and 3D paint tools and palette.
    #[derive(Clone)]
    pub struct TilemapBrush {
        context: EditorContext,
    }

    impl TilemapBrush {
        pub fn current() -> Result<Self, TilemapBrushError> {
            Ok(Self {
                context: EditorContext::current().map_err(TilemapBrushError::EditorContext)?,
            })
        }

        pub fn state(&self) -> Result<TilemapBrushState, TilemapBrushError> {
            decode_state(
                self.context
                    .invoke(api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE, serde_json::json!({}))
                    .map_err(TilemapBrushError::EditorContext)?,
            )
            .map(|(state, _)| state)
        }

        pub fn set(&self, state: TilemapBrushState) -> Result<TilemapBrushState, TilemapBrushError> {
            validate_state(&state)?;
            decode_state(
                self.context
                    .invoke(
                        api::EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE,
                        serde_json::json!({"state": encode_shared(&state)}),
                    )
                    .map_err(TilemapBrushError::EditorContext)?,
            )
            .map(|(state, _)| state)
        }

        pub fn state_with_transform<T: TilemapBrushTransform>(
            &self,
        ) -> Result<(TilemapBrushState, T), TilemapBrushError> {
            let (state, transform) = decode_state(
                self.context
                    .invoke(
                        api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE,
                        serde_json::json!({"dimension": T::DIMENSION.as_str()}),
                    )
                    .map_err(TilemapBrushError::EditorContext)?,
            )?;
            let transform = decode_transform::<T>(transform)?;
            Ok((state, transform))
        }

        pub fn set_with_transform<T: TilemapBrushTransform>(
            &self,
            state: TilemapBrushState,
            transform: T,
        ) -> Result<(TilemapBrushState, T), TilemapBrushError> {
            validate_state(&state)?;
            let mut body = encode_shared(&state);
            if let Some(object) = body.as_object_mut() {
                object.insert("transform".to_owned(), transform.to_json());
            }
            let (updated_state, updated_transform) = decode_state(
                self.context
                    .invoke(
                        api::EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE,
                        serde_json::json!({
                            "dimension": T::DIMENSION.as_str(),
                            "state": body,
                        }),
                    )
                    .map_err(TilemapBrushError::EditorContext)?,
            )?;
            let updated_transform = decode_transform::<T>(updated_transform)?;
            Ok((updated_state, updated_transform))
        }

        pub fn subscribe_changed(&self, handler: impl Fn() + 'static) -> Result<u64, TilemapBrushError> {
            self.context
                .subscribe(EditorEventKind::TilemapBrushChanged, move |_| handler())
                .map_err(TilemapBrushError::EditorContext)
        }

        pub fn unsubscribe_changed(&self, subscription: u64) {
            self.context.events.unsubscribe(subscription);
        }
    }

    fn validate_state(state: &TilemapBrushState) -> Result<(), TilemapBrushError> {
        if state.tile_id < -1 {
            return Err(TilemapBrushError::InvalidTileId { tile_id: state.tile_id });
        }
        if state.auto_tile_set < -1 {
            return Err(TilemapBrushError::InvalidAutoTileSet {
                auto_tile_set: state.auto_tile_set,
            });
        }
        if state.auto_tile_terrain < -1 {
            return Err(TilemapBrushError::InvalidAutoTileTerrain {
                auto_tile_terrain: state.auto_tile_terrain,
            });
        }
        Ok(())
    }

    fn encode_shared(state: &TilemapBrushState) -> serde_json::Value {
        serde_json::json!({
            "tileId": state.tile_id,
            "mode": state.mode as u8,
            "autoTileSet": state.auto_tile_set,
            "autoTileTerrain": state.auto_tile_terrain,
        })
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct WireState {
        tile_id: i32,
        mode: u8,
        #[serde(default = "default_none_index")]
        auto_tile_set: i32,
        #[serde(default = "default_none_index")]
        auto_tile_terrain: i32,
        #[serde(default)]
        transform: Option<serde_json::Value>,
    }

    const fn default_none_index() -> i32 {
        -1
    }

    fn decode_state(
        value: serde_json::Value,
    ) -> Result<(TilemapBrushState, Option<serde_json::Value>), TilemapBrushError> {
        let wire: WireState = serde_json::from_value(value).map_err(TilemapBrushError::InvalidState)?;
        let mode = TilemapPaintMode::from_u8(wire.mode).ok_or(TilemapBrushError::InvalidMode { mode: wire.mode })?;
        if wire.tile_id < -1 {
            return Err(TilemapBrushError::InvalidStateTileId { tile_id: wire.tile_id });
        }
        if wire.auto_tile_set < -1 {
            return Err(TilemapBrushError::InvalidStateAutoTileSet {
                auto_tile_set: wire.auto_tile_set,
            });
        }
        if wire.auto_tile_terrain < -1 {
            return Err(TilemapBrushError::InvalidStateAutoTileTerrain {
                auto_tile_terrain: wire.auto_tile_terrain,
            });
        }
        Ok((
            TilemapBrushState {
                tile_id: wire.tile_id,
                mode,
                auto_tile_set: wire.auto_tile_set,
                auto_tile_terrain: wire.auto_tile_terrain,
            },
            wire.transform,
        ))
    }

    fn decode_transform<T: TilemapBrushTransform>(
        transform: Option<serde_json::Value>,
    ) -> Result<T, TilemapBrushError> {
        let value = transform.ok_or(TilemapBrushError::MissingTransform)?;
        T::from_json(value).map_err(|error| TilemapBrushError::InvalidTransform(Box::new(error)))
    }
}

#[cfg(feature = "plugin")]
pub use plugin_facade::{TilemapBrush, TilemapBrushError, TilemapBrushState, TilemapBrushTransform};

#[cfg(all(test, feature = "plugin"))]
#[path = "tests/brush.rs"]
mod tests;
