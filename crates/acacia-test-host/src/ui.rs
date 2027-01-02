use acacia_script_host::reference::NodeId;
use acacia_test::{FailureKind, TestCommand, TestFailure, UITestAction, UITestCanvas, UITestKey, UITestTarget};
use acacia_ui_mount::systems::window_hit::{UICanvasTarget, hit_test_window};
use acacia_ui_mount::{UIDocumentStore, presentation::*};
use std::collections::BTreeMap;

pub fn resolve(
    world: &acacia_ecs::World,
    aliases: &BTreeMap<String, NodeId>,
    locator: &UITestTarget,
    action: UITestAction,
) -> Result<Vec<TestCommand>, TestFailure> {
    let store = world
        .get_resource::<UIDocumentStore>()
        .ok_or_else(|| TestFailure::new(FailureKind::Capability, "the project has no UI runtime"))?;
    let canvas = match &locator.canvas {
        UITestCanvas::Fixture { canvas } => {
            let node = aliases
                .get(canvas)
                .ok_or_else(|| TestFailure::assertion(format!("unknown UI canvas fixture alias: {canvas}")))?;
            world
                .lookup_by_id(node.value())
                .ok_or_else(|| TestFailure::assertion("UI canvas node is no longer alive"))?
        }
        UITestCanvas::Window { window } => {
            let id = crate::windows::find(world, window)
                .map_err(TestFailure::assertion)?
                .ok_or_else(|| TestFailure::assertion(format!("test window {window:?} is not open")))?;
            let canvases = store
                .iter()
                .filter(|(entity, document)| {
                    world.is_alive(**entity)
                        && document.target_window == id
                        && document.element_handle(world, &locator.element).is_some()
                })
                .map(|(entity, _)| *entity)
                .collect::<Vec<_>>();
            match canvases.as_slice() {
                [canvas] => *canvas,
                [] => {
                    return Err(TestFailure::assertion(format!(
                        "UI element {:?} is not mounted on window {window:?}",
                        locator.element
                    )));
                }
                _ => {
                    return Err(TestFailure::assertion(format!(
                        "UI element {:?} is ambiguous on window {window:?}; use a canvas fixture alias",
                        locator.element
                    )));
                }
            }
        }
    };
    let document = store
        .get(canvas)
        .ok_or_else(|| TestFailure::assertion("UI canvas has no mounted document; wait for a frame"))?;
    let element = &locator.element;
    let mut target = document
        .element_handle(world, element)
        .ok_or_else(|| TestFailure::assertion(format!("UI element is not mounted: {element}")))?;
    if let Some(item) = &locator.item {
        let key = match &item.key {
            UITestKey::Text(text) => acacia_ui_mount::UISelectionKey::Text(text.clone()),
            UITestKey::Integer(value) => acacia_ui_mount::UISelectionKey::Integer(*value),
        };
        target = document
            .collection_item_handle(world, target, &key, &item.element)
            .ok_or_else(|| {
                TestFailure::assertion(format!(
                    "UI item {:?}/{:?} is not mounted in {element:?}",
                    item.key, item.element
                ))
            })?;
    }
    let refused = |error| TestFailure::assertion(format!("UI element {locator:?} refused the operation: {error:?}"));
    let target_node = document
        .resolve(world, target)
        .map_err(|error| TestFailure::assertion(format!("UI element became invalid: {error:?}")))?;
    let views = acacia_ui_mount::ecs_dom::UIWorldViews::new(world);
    let tree = views.tree(document);
    let assertion = match &action {
        UITestAction::ExpectText { value } => Some((
            serde_json::json!(value),
            serde_json::json!(presentation_text(world, document, target).map_err(refused)?),
        )),
        UITestAction::ExpectVisible { value } => {
            Some((serde_json::json!(value), serde_json::json!(tree.is_shown(target_node))))
        }
        UITestAction::ExpectEnabled { value } => Some((
            serde_json::json!(value),
            serde_json::json!(presentation_enabled(world, document, target).map_err(refused)?),
        )),
        UITestAction::ExpectChecked { value } => Some((
            serde_json::json!(value),
            serde_json::json!(presentation_checked(world, document, target).map_err(refused)?),
        )),
        _ => None,
    };
    if let Some((expected, actual)) = assertion {
        equal(element, expected, actual)?;
        return Ok(Vec::new());
    }
    if !tree.is_shown(target_node) || !presentation_enabled(world, document, target).map_err(refused)? {
        return Err(TestFailure::assertion(format!(
            "UI element {locator:?} must be visible and enabled before input"
        )));
    }
    let window = document.target_window.value();
    if matches!(action, UITestAction::TypeText { .. } | UITestAction::Key { .. }) {
        let window_focused = world
            .get_resource::<acacia_window::WindowInputFrames>()
            .and_then(|frames| frames.get(document.target_window).map(|frame| frame.focused()))
            .unwrap_or(false);
        if !window_focused || !within(tree, document.focused_node, target_node) {
            return Err(TestFailure::assertion(
                "UI element must hold keyboard focus before text or key input; click it and wait for a frame",
            ));
        }
        return Ok(vec![match action {
            UITestAction::TypeText { text } => TestCommand::TypeText { window, text },
            UITestAction::Key { key, pressed: true } => TestCommand::Press { window, key },
            UITestAction::Key { key, pressed: false } => TestCommand::Release { window, key },
            _ => unreachable!(),
        }]);
    }
    let rect = presentation_element_rect(world, document, target).map_err(refused)?;
    if rect.width.get() <= 0.0 || rect.height.get() <= 0.0 {
        return Err(TestFailure::assertion("UI element has no pointer area"));
    }
    let x = rect.x + rect.width.get() * 0.5;
    let y = rect.y + rect.height.get() * 0.5;
    if matches!(
        action,
        UITestAction::Click | UITestAction::PointerDown | UITestAction::Scroll { .. }
    ) {
        // Where the engine lands a press there: past mounted canvases and the
        // host boxes, scrollbars and popups drawn over them, as input does.
        let hit = hit_test_window(world, &store, document.target_window, [x, y]);
        let reached = hit.is_some_and(|hit| match hit.target {
            UICanvasTarget::Element(node) => hit.canvas == canvas && within(tree, Some(node), target_node),
            UICanvasTarget::Scrollbar(_) => false,
        });
        if !reached {
            return Err(TestFailure::assertion(
                "UI element center is occluded or not hit-testable",
            ));
        }
    }
    let scale = world
        .get_resource::<acacia_window::Windows>()
        .and_then(|windows| windows.get(document.target_window).map(|state| state.scale_factor))
        .or_else(|| {
            document
                .target_window
                .is_primary()
                .then(|| {
                    world
                        .get_resource::<acacia_window::WindowState>()
                        .map(|state| state.scale_factor)
                })
                .flatten()
        })
        .unwrap_or(1.0) as f32;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(TestFailure::assertion("test window has an invalid scale factor"));
    }
    let mut commands = Vec::new();
    if matches!(action, UITestAction::Click | UITestAction::PointerDown) {
        commands.push(TestCommand::Window {
            window: acacia_core::engine::window_id_from_raw(window).into(),
            action: acacia_test::WindowTestAction::Focus { focused: true },
            source: None,
        });
    }
    commands.push(TestCommand::MovePointer {
        window,
        x: x * scale,
        y: y * scale,
    });
    match action {
        UITestAction::Click | UITestAction::PointerDown => {
            commands.push(TestCommand::PressMouse {
                window,
                button: "LeftButton".into(),
            });
            if action == UITestAction::Click {
                commands.push(TestCommand::ReleaseMouse {
                    window,
                    button: "LeftButton".into(),
                });
            }
        }
        UITestAction::PointerUp => commands.push(TestCommand::ReleaseMouse {
            window,
            button: "LeftButton".into(),
        }),
        UITestAction::Scroll { x, y } => commands.push(TestCommand::Scroll { window, x, y }),
        UITestAction::MovePointer => {}
        _ => unreachable!(),
    }
    Ok(commands)
}

fn within(
    tree: acacia_ui_mount::ecs_dom::UITreeView<'_, '_>,
    mut node: Option<acacia_core::Entity>,
    target: acacia_core::Entity,
) -> bool {
    while let Some(current) = node {
        if current == target {
            return true;
        }
        node = tree.parent(current);
    }
    false
}

fn equal(element: &str, expected: serde_json::Value, actual: serde_json::Value) -> Result<(), TestFailure> {
    if expected == actual {
        return Ok(());
    }
    let mut failure = TestFailure::assertion(format!("UI element {element:?}: expected {expected}, actual {actual}"));
    acacia_test::engine::set_failure_expected(&mut failure, Some(expected));
    acacia_test::engine::set_failure_actual(&mut failure, Some(actual));
    Err(failure)
}

#[cfg(test)]
#[path = "tests/ui.rs"]
mod tests;
