use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::*;
use crate::{EditorEvent, json, native::HostRequest};

#[test]
fn facade_forwards_to_the_same_host_tool_and_rejects_invalid_points() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&requests);
    let context = EditorContext::scoped(
        Rc::new(move |request| {
            let HostRequest::Editor { api, arguments } = request else {
                panic!("unexpected transport")
            };
            recorded.borrow_mut().push((api.clone(), arguments));
            Ok(if api == api::TERRAIN2D_SHAPE_TOOL_GET_STATE {
                json!({"active": true, "selectedPoints": [1, 3]})
            } else {
                json!(null)
            })
        }),
        Default::default(),
        None,
    );
    let point = ShapePoint {
        height: 2.5,
        ..ShapePoint::linear(glam::Vec2::new(2.0, 3.0))
    };
    let tool = context.with(|| {
        let tool = Terrain2DShapeTool::active().unwrap().unwrap();
        assert_eq!(tool.selected_points().unwrap(), [1, 3]);
        tool.set_selected_point(3, point).unwrap();
        assert!(
            tool.set_selected_point(
                3,
                ShapePoint {
                    height: -1.0,
                    ..point
                }
            )
            .is_err()
        );
        tool
    });
    let requests = requests.borrow();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[2].0, api::TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT);
    assert_eq!(requests[2].1, json!({"index": 3, "point": point}));
    assert!(
        tool.selected_points().is_err(),
        "handles cannot escape their editor callback"
    );
}

#[test]
fn inactive_tool_and_session_owned_selection_events() {
    let context = EditorContext::scoped(
        Rc::new(|_| Ok(json!({"active": false, "selectedPoints": []}))),
        Default::default(),
        None,
    );
    context.with(|| assert!(Terrain2DShapeTool::active().unwrap().is_none()));
    let calls = Rc::new(Cell::new(0));
    let observed = Rc::clone(&calls);
    let tool = Terrain2DShapeTool {
        context: context.clone(),
    };
    let subscription = context.with(|| {
        tool.subscribe_selection_changed(move || observed.set(observed.get() + 1))
            .unwrap()
    });
    let event = EditorEvent {
        kind: EditorEventKind::Terrain2DPointSelectionChanged,
        data: json!({}),
    };
    assert!(context.events.raise(&event).is_empty());
    assert_eq!(calls.get(), 1);
    tool.unsubscribe_selection_changed(subscription);
    assert!(context.events.raise(&event).is_empty());
    assert_eq!(calls.get(), 1);
    assert!(context.events.clear().is_empty());
    context.with(|| assert!(tool.subscribe_selection_changed(|| {}).is_err()));
}
