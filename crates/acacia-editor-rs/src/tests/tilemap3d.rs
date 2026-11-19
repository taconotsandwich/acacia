use super::*;
use crate::{EditorEvent, native::HostRequest};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[test]
fn brush_facade_uses_the_host_state_and_session_owned_change_notifications() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&calls);
    let context = EditorContext::scoped(
        Rc::new(move |request| {
            let HostRequest::Editor { api, arguments } = request else {
                panic!("unexpected transport")
            };
            observed.borrow_mut().push((api.clone(), arguments.clone()));
            Ok(if api == api::TILEMAP3D_BRUSH_GET_STATE {
                serde_json::json!({"tileId": 7, "orientation": 0, "mode": 0, "floorAxis": 0, "floorLevel": 0})
            } else {
                arguments["state"].clone()
            })
        }),
        Default::default(),
        None,
    );
    let changed = Rc::new(Cell::new(0));
    let heard = Rc::clone(&changed);
    let (brush, subscription) = context.with(|| {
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
            .subscribe_changed(move || heard.set(heard.get() + 1))
            .unwrap();
        (brush, subscription)
    });
    assert_eq!(calls.borrow().len(), 4);
    assert_eq!(calls.borrow()[1].0, api::TILEMAP3D_BRUSH_SET_STATE);
    let event = EditorEvent {
        kind: EditorEventKind::Tilemap3DBrushChanged,
        data: serde_json::json!({}),
    };
    assert!(context.events.raise(&event).is_empty());
    assert_eq!(changed.get(), 1);
    brush.unsubscribe_changed(subscription);
    assert!(context.events.raise(&event).is_empty());
    assert_eq!(changed.get(), 1);
    assert!(
        brush.state().is_err(),
        "a brush handle cannot escape the editor callback"
    );
}
