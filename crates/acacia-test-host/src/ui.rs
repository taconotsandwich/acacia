use acacia_script_rs::NodeRef;
use acacia_test::{FailureKind, TestCommand, TestFailure, UiTestAction};
use std::collections::BTreeMap;

pub fn resolve(
    world: &acacia_ecs::World,
    aliases: &BTreeMap<String, NodeRef>,
    canvas: &str,
    element: &str,
    action: UiTestAction,
) -> Result<Vec<TestCommand>, TestFailure> {
    use acacia_ui::{presentation::*, UiDocumentStore};
    let commands = {
        let node = aliases.get(canvas).ok_or_else(|| {
            TestFailure::assertion(format!("unknown UI canvas fixture alias: {canvas}"))
        })?;
        let canvas = world
            .lookup_by_id(node.uuid())
            .ok_or_else(|| TestFailure::assertion("UI canvas node is no longer alive"))?;
        let store = world.get_resource::<UiDocumentStore>().ok_or_else(|| {
            TestFailure::new(FailureKind::Capability, "the project has no UI runtime")
        })?;
        let document = store.get(canvas).ok_or_else(|| {
            TestFailure::assertion("UI canvas has no mounted document; wait for a frame")
        })?;
        let target = document.element_handle(element).ok_or_else(|| {
            TestFailure::assertion(format!("UI element is not mounted: {element}"))
        })?;
        let refused = |error| {
            TestFailure::assertion(format!(
                "UI element {element:?} refused the operation: {error:?}"
            ))
        };
        match action {
            UiTestAction::Click => {
                if document.target_window != acacia_window::PRIMARY_WINDOW_ID {
                    return Err(TestFailure::new(
                        FailureKind::Capability,
                        "test pointer input requires a canvas on the primary window",
                    ));
                }
                if !presentation_visible(document, target).map_err(refused)?
                    || !presentation_enabled(document, target).map_err(refused)?
                {
                    return Err(TestFailure::assertion(format!(
                        "UI element {element:?} must be visible and enabled before clicking"
                    )));
                }
                let rect = presentation_element_rect(world, document, target).map_err(refused)?;
                let width = rect.width.get();
                let height = rect.height.get();
                if width <= 0.0 || height <= 0.0 {
                    return Err(TestFailure::assertion("UI element has no clickable area"));
                }
                let x = rect.x + width * 0.5;
                let y = rect.y + height * 0.5;
                let hit = presentation_hit_test(world, document, [x, y]).element.get();
                let target_node = document.resolve(target).map_err(|error| {
                    TestFailure::assertion(format!("UI element became invalid: {error:?}"))
                })?;
                let mut hit_node = hit.and_then(|hit| document.resolve(hit).ok());
                while hit_node.is_some_and(|node| node != target_node) {
                    hit_node = document.view().parent(hit_node.expect("hit exists"));
                }
                if hit_node != Some(target_node) {
                    return Err(TestFailure::assertion(
                        "UI element center is occluded or not hit-testable",
                    ));
                }
                let scale = world
                    .get_resource::<acacia_window::WindowState>()
                    .map(|window| window.scale_factor)
                    .or_else(|| {
                        world
                            .get_resource::<acacia_window::Windows>()
                            .and_then(|windows| {
                                windows
                                    .get(acacia_window::PRIMARY_WINDOW_ID)
                                    .map(|window| window.scale_factor)
                            })
                    })
                    .unwrap_or(1.0) as f32;
                let scale = scale.max(0.0001);
                vec![
                    acacia_test::TestCommand::MovePointer {
                        x: x * scale,
                        y: y * scale,
                    },
                    acacia_test::TestCommand::PressMouse {
                        button: "LeftButton".into(),
                    },
                    acacia_test::TestCommand::ReleaseMouse {
                        button: "LeftButton".into(),
                    },
                ]
            }
            UiTestAction::ExpectText { value } => {
                equal(
                    element,
                    serde_json::json!(value),
                    serde_json::json!(presentation_text(document, target).map_err(refused)?),
                )?;
                Vec::new()
            }
            UiTestAction::ExpectVisible { value } => {
                equal(
                    element,
                    serde_json::json!(value),
                    serde_json::json!(presentation_visible(document, target).map_err(refused)?),
                )?;
                Vec::new()
            }
            UiTestAction::ExpectEnabled { value } => {
                equal(
                    element,
                    serde_json::json!(value),
                    serde_json::json!(presentation_enabled(document, target).map_err(refused)?),
                )?;
                Vec::new()
            }
            UiTestAction::ExpectChecked { value } => {
                equal(
                    element,
                    serde_json::json!(value),
                    serde_json::json!(presentation_checked(document, target).map_err(refused)?),
                )?;
                Vec::new()
            }
        }
    };
    Ok(commands)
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
