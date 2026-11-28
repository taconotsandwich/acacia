use acacia_script_rs::NodeRef;
use acacia_test::{
    FailureKind, TestCommand, TestFailure, UiTestAction, UiTestCanvas, UiTestKey, UiTestTarget,
};
use acacia_ui_mount::{UiDocumentStore, presentation::*};
use std::collections::BTreeMap;

pub fn resolve(
    world: &acacia_ecs::World,
    aliases: &BTreeMap<String, NodeRef>,
    locator: &UiTestTarget,
    action: UiTestAction,
) -> Result<Vec<TestCommand>, TestFailure> {
    let store = world.get_resource::<UiDocumentStore>().ok_or_else(|| {
        TestFailure::new(FailureKind::Capability, "the project has no UI runtime")
    })?;
    let canvas = match &locator.canvas {
        UiTestCanvas::Fixture { canvas } => {
            let node = aliases.get(canvas).ok_or_else(|| {
                TestFailure::assertion(format!("unknown UI canvas fixture alias: {canvas}"))
            })?;
            world
                .lookup_by_id(node.uuid())
                .ok_or_else(|| TestFailure::assertion("UI canvas node is no longer alive"))?
        }
        UiTestCanvas::Window { window } => {
            let id = crate::windows::find(world, window)
                .map_err(TestFailure::assertion)?
                .ok_or_else(|| {
                    TestFailure::assertion(format!("test window {window:?} is not open"))
                })?;
            let canvases = store
                .iter()
                .filter(|(entity, document)| {
                    world.is_alive(**entity)
                        && document.target_window == id
                        && document.element_handle(&locator.element).is_some()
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
    let document = store.get(canvas).ok_or_else(|| {
        TestFailure::assertion("UI canvas has no mounted document; wait for a frame")
    })?;
    let element = &locator.element;
    let mut target = document
        .element_handle(element)
        .ok_or_else(|| TestFailure::assertion(format!("UI element is not mounted: {element}")))?;
    if let Some(item) = &locator.item {
        let key = match &item.key {
            UiTestKey::Text(text) => acacia_ui_mount::UiSelectionKey::Text(text.clone()),
            UiTestKey::Integer(value) => acacia_ui_mount::UiSelectionKey::Integer(*value),
        };
        target = document
            .collection_item_handle(target, &key, &item.element)
            .ok_or_else(|| {
                TestFailure::assertion(format!(
                    "UI item {:?}/{:?} is not mounted in {element:?}",
                    item.key, item.element
                ))
            })?;
    }
    let refused = |error| {
        TestFailure::assertion(format!(
            "UI element {locator:?} refused the operation: {error:?}"
        ))
    };
    let assertion = match &action {
        UiTestAction::ExpectText { value } => Some((
            serde_json::json!(value),
            serde_json::json!(presentation_text(document, target).map_err(refused)?),
        )),
        UiTestAction::ExpectVisible { value } => Some((
            serde_json::json!(value),
            serde_json::json!(presentation_visible(document, target).map_err(refused)?),
        )),
        UiTestAction::ExpectEnabled { value } => Some((
            serde_json::json!(value),
            serde_json::json!(presentation_enabled(document, target).map_err(refused)?),
        )),
        UiTestAction::ExpectChecked { value } => Some((
            serde_json::json!(value),
            serde_json::json!(presentation_checked(document, target).map_err(refused)?),
        )),
        _ => None,
    };
    if let Some((expected, actual)) = assertion {
        equal(element, expected, actual)?;
        return Ok(Vec::new());
    }
    if !presentation_visible(document, target).map_err(refused)?
        || !presentation_enabled(document, target).map_err(refused)?
    {
        return Err(TestFailure::assertion(format!(
            "UI element {locator:?} must be visible and enabled before input"
        )));
    }
    let window = document.target_window.0;
    let target_node = document
        .resolve(target)
        .map_err(|error| TestFailure::assertion(format!("UI element became invalid: {error:?}")))?;
    if matches!(
        action,
        UiTestAction::TypeText { .. } | UiTestAction::Key { .. }
    ) {
        let window_focused = world
            .get_resource::<acacia_window::WindowInputFrames>()
            .and_then(|frames| {
                frames
                    .get(document.target_window)
                    .map(|frame| frame.focused())
            })
            .unwrap_or(false);
        if !window_focused || !within(document, document.focused_node, target_node) {
            return Err(TestFailure::assertion(
                "UI element must hold keyboard focus before text or key input; click it and wait for a frame",
            ));
        }
        return Ok(vec![match action {
            UiTestAction::TypeText { text } => TestCommand::TypeText { window, text },
            UiTestAction::Key { key, pressed: true } => TestCommand::Press { window, key },
            UiTestAction::Key {
                key,
                pressed: false,
            } => TestCommand::Release { window, key },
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
        UiTestAction::Click | UiTestAction::PointerDown | UiTestAction::Scroll { .. }
    ) {
        let mut canvases = store
            .iter()
            .filter(|(entity, state)| {
                world.is_alive(**entity) && state.target_window == document.target_window
            })
            .collect::<Vec<_>>();
        canvases.sort_by_key(|(entity, state)| std::cmp::Reverse((state.sort_order, **entity)));
        let hit = canvases.into_iter().find_map(|(entity, state)| {
            presentation_hit_test(world, state, [x, y])
                .element
                .get()
                .map(|hit| (*entity, state, hit))
        });
        if !hit.is_some_and(|(entity, state, hit)| {
            entity == canvas && within(state, state.resolve(hit).ok(), target_node)
        }) {
            return Err(TestFailure::assertion(
                "UI element center is occluded or not hit-testable",
            ));
        }
    }
    let scale = world
        .get_resource::<acacia_window::Windows>()
        .and_then(|windows| {
            windows
                .get(document.target_window)
                .map(|state| state.scale_factor)
        })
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
        return Err(TestFailure::assertion(
            "test window has an invalid scale factor",
        ));
    }
    let mut commands = Vec::new();
    if matches!(action, UiTestAction::Click | UiTestAction::PointerDown) {
        commands.push(TestCommand::Window {
            window: window.into(),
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
        UiTestAction::Click | UiTestAction::PointerDown => {
            commands.push(TestCommand::PressMouse {
                window,
                button: "LeftButton".into(),
            });
            if action == UiTestAction::Click {
                commands.push(TestCommand::ReleaseMouse {
                    window,
                    button: "LeftButton".into(),
                });
            }
        }
        UiTestAction::PointerUp => commands.push(TestCommand::ReleaseMouse {
            window,
            button: "LeftButton".into(),
        }),
        UiTestAction::Scroll { x, y } => commands.push(TestCommand::Scroll { window, x, y }),
        UiTestAction::MovePointer => {}
        _ => unreachable!(),
    }
    Ok(commands)
}

fn within(
    document: &acacia_ui_mount::MountedUiInstance,
    mut node: Option<u32>,
    target: u32,
) -> bool {
    while let Some(current) = node {
        if current == target {
            return true;
        }
        node = document.view().parent(current);
    }
    false
}

fn equal(
    element: &str,
    expected: serde_json::Value,
    actual: serde_json::Value,
) -> Result<(), TestFailure> {
    if expected == actual {
        return Ok(());
    }
    let mut failure = TestFailure::assertion(format!(
        "UI element {element:?}: expected {expected}, actual {actual}"
    ));
    failure.expected = Some(Box::new(expected));
    failure.actual = Some(Box::new(actual));
    Err(failure)
}

#[cfg(test)]
#[path = "tests/ui.rs"]
mod tests;
