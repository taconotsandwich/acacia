use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use acacia_editor_rs::{EditorContextError, EditorPluginSession, menu_item};
use acacia_tilemap_editor::brush::{TilemapBrush, TilemapBrushError, TilemapPaintMode};
use acacia_tilemap_editor::routes::api;

use super::*;

thread_local! {
    static BRUSH: RefCell<Option<(TilemapBrush, u64)>> = const { RefCell::new(None) };
    static BRUSH_CHANGES: Cell<u32> = const { Cell::new(0) };
}

#[menu_item("Tools/Tilemap Brush Fixture/Set Every Mode")]
fn set_every_mode() {
    let brush = TilemapBrush::current().unwrap();
    let (mut state, mut transform) = brush.state_with_transform::<Tilemap3DTransform>().unwrap();
    transform.orientation = CellOrientation::new(17).unwrap();
    transform.floor_axis = CellAxis::PositiveZ;
    transform.floor_level = -3;
    for mode in [
        TilemapPaintMode::Erase,
        TilemapPaintMode::BoxFill,
        TilemapPaintMode::BoxErase,
    ] {
        state.mode = mode;
        assert_eq!(brush.set_with_transform(state, transform).unwrap(), (state, transform));
    }
    let subscription = brush
        .subscribe_changed(|| BRUSH_CHANGES.set(BRUSH_CHANGES.get() + 1))
        .unwrap();
    BRUSH.set(Some((brush, subscription)));
}

#[test]
fn brush_facade_uses_the_host_state_and_session_owned_change_notifications() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&calls);
    let session = EditorPluginSession::new(move |route, arguments| {
        observed.borrow_mut().push((route.to_owned(), arguments.clone()));
        Ok(if route == api::EDITOR_SESSION_TILEMAP_BRUSH_GET_STATE {
            serde_json::json!({
                "tileId": 7,
                "mode": 0,
                "autoTileSet": -1,
                "autoTileTerrain": -1,
                "transform": {"orientation": 0, "floorAxis": 0, "floorLevel": 0}
            })
        } else {
            arguments["state"].clone()
        })
    });
    session
        .call(
            "command",
            &serde_json::json!("menu:Tools/Tilemap Brush Fixture/Set Every Mode"),
        )
        .unwrap();
    let (brush, subscription) = BRUSH.take().unwrap();
    assert_eq!(calls.borrow().len(), 4);
    assert_eq!(calls.borrow()[1].0, api::EDITOR_SESSION_TILEMAP_BRUSH_SET_STATE);
    assert_eq!(calls.borrow()[1].1["dimension"], "3d");
    let event = serde_json::json!({"kind": "tilemapBrushChanged"});
    assert_eq!(session.call("event", &event).unwrap(), serde_json::json!([]));
    assert_eq!(BRUSH_CHANGES.get(), 1);
    brush.unsubscribe_changed(subscription);
    assert_eq!(session.call("event", &event).unwrap(), serde_json::json!([]));
    assert_eq!(BRUSH_CHANGES.get(), 1);
    assert!(
        matches!(
            brush.state(),
            Err(TilemapBrushError::EditorContext(EditorContextError::OutsideCallback))
        ),
        "a brush handle cannot escape the editor callback"
    );
}
