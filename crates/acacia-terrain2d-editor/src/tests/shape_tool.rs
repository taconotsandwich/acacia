use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_editor_rs::{EditorContextError, EditorPluginSession, json};
use acacia_script_rs::script::editor::menu_item;

use super::*;

thread_local! {
    static TOOL: RefCell<Option<Terrain2DShapeTool>> = const { RefCell::new(None) };
    static SUBSCRIPTION: Cell<Option<u64>> = const { Cell::new(None) };
    static SELECTION_CHANGES: Cell<u32> = const { Cell::new(0) };
}

fn point() -> SplinePoint2D {
    SplinePoint2D {
        position: glam::Vec2::new(2.0, 3.0),
        ..SplinePoint2D::default()
    }
}

fn style() -> ShapePointStyle {
    ShapePointStyle {
        height: 2.5,
        ..ShapePointStyle::default()
    }
}

#[menu_item("Tools/Terrain Shape Tool Fixture/Edit Selected Point")]
fn edit_selected_point() {
    let tool = Terrain2DShapeTool::active().unwrap().unwrap();
    assert_eq!(tool.selected_points().unwrap(), [1, 3]);
    tool.set_selected_point(3, point(), style()).unwrap();
    assert!(matches!(
        tool.set_selected_point(
            3,
            point(),
            ShapePointStyle {
                height: -1.0,
                ..style()
            }
        ),
        Err(Terrain2DShapeToolError::InvalidPoint(TerrainError::PointHeight))
    ));
    assert!(matches!(
        tool.set_selected_point(
            3,
            SplinePoint2D {
                position: glam::Vec2::NAN,
                ..point()
            },
            style()
        ),
        Err(Terrain2DShapeToolError::InvalidPoint(TerrainError::Spline(_)))
    ));
    TOOL.set(Some(tool));
}

#[test]
fn facade_forwards_to_the_same_host_tool_and_rejects_invalid_points() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&requests);
    let session = EditorPluginSession::new(move |route, arguments| {
        recorded.borrow_mut().push((route.to_owned(), arguments));
        Ok(if route == api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_GET_STATE {
            json!({"active": true, "selectedPoints": [1, 3]})
        } else {
            json!(null)
        })
    });
    session
        .call(
            "command",
            &json!("menu:Tools/Terrain Shape Tool Fixture/Edit Selected Point"),
        )
        .unwrap();
    let tool = TOOL.take().unwrap();
    let requests = requests.borrow();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests[2].0,
        api::EDITOR_SESSION_TERRAIN2D_SHAPE_TOOL_SET_SELECTED_POINT
    );
    assert_eq!(requests[2].1, json!({"index": 3, "point": point(), "style": style()}));
    assert!(
        matches!(
            tool.selected_points(),
            Err(Terrain2DShapeToolError::EditorContext(
                EditorContextError::OutsideCallback
            ))
        ),
        "handles cannot escape their editor callback"
    );
}

#[menu_item("Tools/Terrain Shape Tool Fixture/Watch Selection")]
fn watch_selection() {
    assert!(Terrain2DShapeTool::active().unwrap().is_none());
    let tool = Terrain2DShapeTool {
        context: EditorContext::current().unwrap(),
    };
    let subscription = tool
        .subscribe_selection_changed(|| SELECTION_CHANGES.set(SELECTION_CHANGES.get() + 1))
        .unwrap();
    SUBSCRIPTION.set(Some(subscription));
    TOOL.set(Some(tool));
}

#[test]
fn inactive_tool_and_session_owned_selection_events() {
    let session = EditorPluginSession::new(|_, _| Ok(json!({"active": false, "selectedPoints": []})));
    session
        .call(
            "command",
            &json!("menu:Tools/Terrain Shape Tool Fixture/Watch Selection"),
        )
        .unwrap();
    let tool = TOOL.take().unwrap();
    let event = json!({"kind": "terrain2dPointSelectionChanged"});
    assert_eq!(session.call("event", &event).unwrap(), json!([]));
    assert_eq!(SELECTION_CHANGES.get(), 1);
    tool.unsubscribe_selection_changed(SUBSCRIPTION.take().unwrap());
    assert_eq!(session.call("event", &event).unwrap(), json!([]));
    assert_eq!(SELECTION_CHANGES.get(), 1);
    assert!(session.shutdown().is_empty());
    assert!(matches!(
        tool.subscribe_selection_changed(|| {}),
        Err(Terrain2DShapeToolError::EditorContext(
            EditorContextError::OutsideCallback
        ))
    ));
}
