use super::*;
use crate::{UIDrawItem, presentation_draw_list, replace_presentation_draw_list};
use acacia_core::Color;
use acacia_ui_api::{UICommandError, UIDrawKind, UIFillRule};

pub const LIME: Color = Color::new(0.0, 1.0, 0.0, 1.0);
pub const RED: Color = Color::new(1.0, 0.0, 0.0, 1.0);
pub const WHITE: Color = Color::WHITE;

/// A `<canvas>` element 100 pixels square, its top left at (10, 20).
pub const DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
canvas { display: block; margin-left: 10px; margin-top: 20px; width: 100px; height: 100px; }
.bold { font-weight: 700; }
</style></head><body><canvas id="draw"></canvas><div id="box"></div></body></html>"#;

pub fn item(kind: UIDrawKind, bounds: [f32; 4], fill: Color, data: &str) -> UIDrawItem {
    UIDrawItem {
        kind,
        fill_rule: UIFillRule::NonZero,
        bounds,
        fill,
        stroke: RED,
        stroke_width: 0.0,
        font_size: 16.0,
        data: data.into(),
    }
}

pub fn replace(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    id: &str,
    items: Vec<UIDrawItem>,
) -> Result<bool, UICommandError> {
    let store = world.resource_mut::<UIDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    let element = state.element_handle(id).unwrap();
    replace_presentation_draw_list(state, element, items)
}

/// Only a `<canvas>` element holds a draw list, and a list paint could not
/// draw is refused whole, leaving what the element drew before.
pub fn only_a_canvas_element_takes_a_list_it_can_draw() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let kept = vec![item(UIDrawKind::Rect, [0.0, 0.0, 10.0, 10.0], LIME, "")];
    assert_eq!(replace(&mut world, entity, "draw", kept.clone()), Ok(true));
    assert_eq!(
        replace(&mut world, entity, "box", kept.clone()),
        Err(UICommandError::WrongValueKind)
    );
    let undrawable = [
        item(UIDrawKind::Rect, [f32::NAN, 0.0, 10.0, 10.0], LIME, ""),
        item(
            UIDrawKind::Rect,
            [0.0, 0.0, 10.0, 10.0],
            Color::new(0.0, f32::INFINITY, 0.0, 1.0),
            "",
        ),
        UIDrawItem {
            stroke_width: -1.0,
            ..item(UIDrawKind::Path, [0.0; 4], LIME, "M 0 0 L 1 1")
        },
        UIDrawItem {
            font_size: 0.0,
            ..item(UIDrawKind::Text, [0.0; 4], WHITE, "Hi")
        },
    ];
    for bad in undrawable {
        let items = vec![kept[0].clone(), bad];
        assert_eq!(
            replace(&mut world, entity, "draw", items),
            Err(UICommandError::WrongValueKind)
        );
    }
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = state.element_handle("draw").unwrap();
    assert_eq!(presentation_draw_list(state, element), Ok(kept));
}
