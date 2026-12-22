use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use acacia_editor_rs::{EditorContextError, EditorPluginSession};
use acacia_script_rs::script::editor::menu_item;

use super::*;

thread_local! {
    static BRUSH: RefCell<Option<(Tilemap3DBrush, u64)>> = const { RefCell::new(None) };
    static BRUSH_CHANGES: Cell<u32> = const { Cell::new(0) };
}

#[menu_item("Tools/Tilemap Brush Fixture/Set Every Mode")]
fn set_every_mode() {
    let brush = Tilemap3DBrush::current().unwrap();
    let mut state = brush.state().unwrap();
    state.orientation = CellOrientation::new(17).unwrap();
    state.floor_axis = CellAxis::PositiveZ;
    state.floor_level = -3;
    for mode in [
        Tilemap3DPaintMode::Erase,
        Tilemap3DPaintMode::BoxFill,
        Tilemap3DPaintMode::BoxErase,
    ] {
        state.mode = mode;
        assert_eq!(brush.set(state).unwrap(), state);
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
        Ok(if route == api::EDITOR_SESSION_TILEMAP3D_BRUSH_GET_STATE {
            serde_json::json!({"tileId": 7, "orientation": 0, "mode": 0, "floorAxis": 0, "floorLevel": 0})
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
    assert_eq!(calls.borrow()[1].0, api::EDITOR_SESSION_TILEMAP3D_BRUSH_SET_STATE);
    let event = serde_json::json!({"kind": "tilemap3dBrushChanged"});
    assert_eq!(session.call("event", &event).unwrap(), serde_json::json!([]));
    assert_eq!(BRUSH_CHANGES.get(), 1);
    brush.unsubscribe_changed(subscription);
    assert_eq!(session.call("event", &event).unwrap(), serde_json::json!([]));
    assert_eq!(BRUSH_CHANGES.get(), 1);
    assert!(
        matches!(
            brush.state(),
            Err(Tilemap3DBrushError::EditorContext(EditorContextError::OutsideCallback))
        ),
        "a brush handle cannot escape the editor callback"
    );
}
