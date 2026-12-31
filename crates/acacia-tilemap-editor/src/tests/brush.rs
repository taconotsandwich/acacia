use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use acacia_editor_rs::{EditorContextError, EditorPluginSession, menu_item};
use serde::Deserialize;

use super::*;
use crate::dimension::TilemapDimension;
use crate::routes::api;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FakeTransform {
    step: u8,
}

#[derive(Debug, thiserror::Error)]
enum FakeTransformError {
    #[error("Invalid transform JSON: {0}")]
    InvalidJson(#[source] serde_json::Error),
    #[error("Invalid step {step}")]
    InvalidStep { step: u8 },
}

#[derive(Deserialize)]
struct WireFakeTransform {
    step: u8,
}

impl TilemapBrushTransform for FakeTransform {
    const DIMENSION: TilemapDimension = TilemapDimension::D2;
    type Error = FakeTransformError;

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "step": self.step })
    }

    fn from_json(value: serde_json::Value) -> Result<Self, Self::Error> {
        let wire: WireFakeTransform = serde_json::from_value(value).map_err(FakeTransformError::InvalidJson)?;
        if wire.step > 7 {
            return Err(FakeTransformError::InvalidStep { step: wire.step });
        }
        Ok(Self { step: wire.step })
    }
}

thread_local! {
    static BRUSH: RefCell<Option<(TilemapBrush, u64)>> = const { RefCell::new(None) };
    static BRUSH_CHANGES: Cell<u32> = const { Cell::new(0) };
}

#[menu_item("Tools/Tilemap Brush Fixture/Set Shared And Transform")]
fn set_shared_and_transform() {
    let brush = TilemapBrush::current().unwrap();
    let mut state = brush.state().unwrap();
    for mode in [
        TilemapPaintMode::Erase,
        TilemapPaintMode::BoxFill,
        TilemapPaintMode::BoxErase,
        TilemapPaintMode::AutoTile,
    ] {
        state.mode = mode;
        assert_eq!(brush.set(state).unwrap(), state);
    }
    state.auto_tile_set = 1;
    state.auto_tile_terrain = 2;
    assert_eq!(brush.set(state).unwrap(), state);
    assert!(matches!(
        brush.set(TilemapBrushState { tile_id: -2, ..state }),
        Err(TilemapBrushError::InvalidTileId { tile_id: -2 })
    ));
    assert!(matches!(
        brush.set(TilemapBrushState {
            auto_tile_set: -2,
            ..state
        }),
        Err(TilemapBrushError::InvalidAutoTileSet { set: -2 })
    ));
    assert!(matches!(
        brush.set(TilemapBrushState {
            auto_tile_terrain: -2,
            ..state
        }),
        Err(TilemapBrushError::InvalidAutoTileTerrain { terrain: -2 })
    ));
    let (read_state, read_transform) = brush.state_with_transform::<FakeTransform>().unwrap();
    assert_eq!(read_state.tile_id, 7);
    assert_eq!(read_state.auto_tile_set, 0);
    assert_eq!(read_state.auto_tile_terrain, 1);
    assert_eq!(read_transform, FakeTransform { step: 4 });
    let (updated_state, updated_transform) = brush.set_with_transform(state, FakeTransform { step: 6 }).unwrap();
    assert_eq!(updated_state, state);
    assert_eq!(updated_transform, FakeTransform { step: 6 });

    let subscription = brush
        .subscribe_changed(|| BRUSH_CHANGES.set(BRUSH_CHANGES.get() + 1))
        .unwrap();
    BRUSH.set(Some((brush, subscription)));
}

#[test]
fn brush_facade_uses_shared_state_dimension_transforms_and_change_events() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&calls);
    let session = EditorPluginSession::new(move |route, arguments| {
        observed.borrow_mut().push((route.to_owned(), arguments.clone()));
        Ok(if route == api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE {
            if arguments.get("dimension").and_then(|value| value.as_str()) == Some("2d") {
                serde_json::json!({
                    "tileId": 7,
                    "mode": 0,
                    "autoTileSet": 0,
                    "autoTileTerrain": 1,
                    "transform": {"step": 4}
                })
            } else {
                serde_json::json!({
                    "tileId": 7,
                    "mode": 0,
                    "autoTileSet": -1,
                    "autoTileTerrain": -1
                })
            }
        } else {
            arguments["state"].clone()
        })
    });
    session
        .call(
            "command",
            &serde_json::json!("menu:Tools/Tilemap Brush Fixture/Set Shared And Transform"),
        )
        .unwrap();
    let (brush, subscription) = BRUSH.take().unwrap();
    assert_eq!(calls.borrow().len(), 8);
    assert_eq!(calls.borrow()[6].1["dimension"], "2d");
    assert_eq!(calls.borrow()[7].1["dimension"], "2d");
    let event = serde_json::json!({"kind": "tilemapBrushChanged"});
    assert_eq!(session.call("event", &event).unwrap(), serde_json::json!([]));
    assert_eq!(BRUSH_CHANGES.get(), 1);
    brush.unsubscribe_changed(subscription);
    assert_eq!(session.call("event", &event).unwrap(), serde_json::json!([]));
    assert_eq!(BRUSH_CHANGES.get(), 1);
    assert!(matches!(
        brush.state(),
        Err(TilemapBrushError::EditorContext(EditorContextError::OutsideCallback))
    ));
}
