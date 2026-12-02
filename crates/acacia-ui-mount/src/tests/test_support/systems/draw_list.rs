use super::*;
use crate::{UiDrawItem, presentation_draw_list, replace_presentation_draw_list};
use acacia_core::Color;
use acacia_ui_api::{UiCommandError, UiDrawKind, UiFillRule};

pub const LIME: Color = Color::new(0.0, 1.0, 0.0, 1.0);
pub const RED: Color = Color::new(1.0, 0.0, 0.0, 1.0);
pub const WHITE: Color = Color::WHITE;

/// A `<ui-draw>` element 100 pixels square, its top left at (10, 20).
pub const DOC: &str = r#"<html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
ui-draw { display: block; margin-left: 10px; margin-top: 20px; width: 100px; height: 100px; }
.bold { font-weight: 700; }
</style></head><body><ui-draw id="draw"></ui-draw><div id="box"></div></body></html>"#;

pub fn item(kind: UiDrawKind, bounds: [f32; 4], fill: Color, data: &str) -> UiDrawItem {
    UiDrawItem {
        kind,
        fill_rule: UiFillRule::NonZero,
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
    items: Vec<UiDrawItem>,
) -> Result<bool, UiCommandError> {
    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    let element = state.element_handle(id).unwrap();
    replace_presentation_draw_list(state, element, items)
}

/// Only a `<ui-draw>` element holds a draw list, and a list paint could not
/// draw is refused whole, leaving what the element drew before.
pub fn only_a_ui_draw_element_takes_a_list_it_can_draw() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let kept = vec![item(UiDrawKind::Rect, [0.0, 0.0, 10.0, 10.0], LIME, "")];
    assert_eq!(replace(&mut world, entity, "draw", kept.clone()), Ok(true));
    assert_eq!(
        replace(&mut world, entity, "box", kept.clone()),
        Err(UiCommandError::WrongValueKind)
    );
    let undrawable = [
        item(UiDrawKind::Rect, [f32::NAN, 0.0, 10.0, 10.0], LIME, ""),
        item(
            UiDrawKind::Rect,
            [0.0, 0.0, 10.0, 10.0],
            Color::new(0.0, f32::INFINITY, 0.0, 1.0),
            "",
        ),
        UiDrawItem {
            stroke_width: -1.0,
            ..item(UiDrawKind::Path, [0.0; 4], LIME, "M 0 0 L 1 1")
        },
        UiDrawItem {
            font_size: 0.0,
            ..item(UiDrawKind::Text, [0.0; 4], WHITE, "Hi")
        },
    ];
    for bad in undrawable {
        let items = vec![kept[0].clone(), bad];
        assert_eq!(
            replace(&mut world, entity, "draw", items),
            Err(UiCommandError::WrongValueKind)
        );
    }
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = state.element_handle("draw").unwrap();
    assert_eq!(presentation_draw_list(state, element), Ok(kept));
}
